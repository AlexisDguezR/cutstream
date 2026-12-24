//! Rendering the kept clips as vertical 1080×1920 MP4s with burned-in
//! captions.
//!
//! Per clip:
//! 1. Video: for a VOD link, yt-dlp downloads only `start-5s .. end+5s`
//!    (measured: 38 s of 1080p60 in 8 s, starting exactly where requested,
//!    so transcript times line up), kept in `sections/` for re-renders. A
//!    local file is read in place.
//! 2. Captions: `captions.rs` writes an ASS file from the transcript (with
//!    the user's word fixes).
//! 3. ffmpeg crops/pads to 9:16 (`cropMode`), burns in the captions and
//!    encodes H.264 + AAC into the output folder.
//!
//! A clip is skipped if it was already rendered with the same edges, layout
//! and caption text.

use std::collections::hash_map::DefaultHasher;
use std::fs;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use crate::ctx::AppHandle;
#[cfg(feature = "gui")]
use crate::ctx::Manager;

use crate::jobs::{self, Job, JobProgress, Source, Stage};
use crate::scoring::{self, Clip};
use crate::tasks::{self, StepError, Task};
use crate::layout::{self, Layout};
use crate::{captions, cta, settings, tools, transcribe, translate};

/// Extra video downloaded on each side of a clip (sections start on a
/// keyframe, and the user may want to nudge edges later).
const MARGIN_MS: u64 = 5_000;
/// Share of a clip's progress bar for downloading its video, when needed.
const DOWNLOAD_SHARE: f64 = 0.3;
/// Where encoding ends in a clip's progress: ffmpeg's last frame isn't the
/// end (it still finishes the file, then it's copied to the output folder).
const ENCODE_END: f64 = 0.95;

/// Render every kept clip (or just the ones in `only`); updates
/// `clips.json` with each output as it's done. Returns a note for the
/// review screen when something was done differently than asked (the
/// caption font couldn't be downloaded).
pub fn run(app: &AppHandle, task: &Task, job: &Job, only: Option<&[String]>) -> Result<Option<String>, StepError> {
    let mut clips = scoring::load_clips(app, &job.id)?;
    let kept: Vec<usize> = (0..clips.len())
        .filter(|&i| clips[i].keep && only.is_none_or(|ids| ids.contains(&clips[i].id)))
        .collect();
    if kept.is_empty() {
        return Err(tr!("Select at least one clip to render.", "Elige al menos un clip para renderizar.").into());
    }
    let ffmpeg = tools::find_ffmpeg_with_captions()
        .ok_or_else(tools::no_captions)?;
    let settings = settings::load(app).unwrap_or_default();
    let out_dir = output_dir(app, &settings, job)?;
    let _ = app.asset_protocol_scope().allow_directory(&out_dir, true);
    let work_root = jobs::job_dir(app, &job.id)?.join("render");
    let sections = jobs::job_dir(app, &job.id)?.join(SECTIONS_DIR);
    let transcript = transcribe::load(app, &job.id)?;
    let words = transcribe::collapse_repeats(transcript.words);
    let layout = jobs::layout_for(app, job);
    let style = settings.caption_style.clone().sanitized();
    let encoder = crate::system::effective(&settings).encoder;
    // A Google font downloads on first use. Offline, captions are drawn in
    // the fallback font rather than failing the render, and the review
    // screen says so.
    let mut note = None;
    if !crate::fonts::is_system(&style.font) {
        if let Err(e) = crate::fonts::get(&style.font, style.bold) {
            log::warn!("caption font {}: {e}", style.font);
        }
    }
    let font_file = crate::fonts::render_file(&style.font, style.bold);
    if !crate::fonts::is_system(&style.font) && font_file.is_none() {
        note = Some(tr!(
            "{} couldn't be downloaded, so these captions use {}. Check the internet connection and render again.",
            "No se pudo descargar {}, así que estos subtítulos usan {}. Revisa la conexión a internet y vuelve a renderizar.",
            style.font,
            crate::fonts::FALLBACK
        ));
    }

    let normalize_audio = settings.normalize_audio;
    let quality = settings.render_quality.clone();
    let output = Output { normalize_audio, quality: &quality };

    // Captions in another language: translate the clips about to render
    // (those not translated yet, or whose words changed).
    if let Some(lang) = translate::target(job) {
        let these: Vec<&Clip> = kept.iter().map(|&i| &clips[i]).collect();
        let report = |detail: &str| {
            let mut p = JobProgress::new(&job.id, Stage::Render);
            p.detail = Some(detail.into());
            p.emit(app);
        };
        let need_hooks = layout.hook.enabled || these.iter().any(|c| c.layout.as_ref().is_some_and(|l| l.hook.enabled));
        translate::ensure(app, task, job, &these, &words, need_hooks, &report).map_err(|e| match e {
            StepError::Failed(m) => StepError::Failed(tr!(
                "Couldn't translate the captions into {}: {m} To render them as spoken, set the caption language to Same as the video in Look.",
                "No se pudieron traducir los subtítulos al {}: {m} Para renderizarlos como se dijeron, elige Igual que el video como idioma de subtítulos en Estilo.",
                translate::display_name(&lang)
            )),
            cancelled => cancelled,
        })?;
    }
    let translations = translate::load(app, &job.id);
    let key_words = crate::keywords::Picker::load(app, &job.id);
    // Typed emoji need the emoji font: downloaded now, once (left out
    // without it).
    let has_emoji = kept.iter().any(|&i| {
        let c = &clips[i];
        crate::emoji::has(&c.title)
            || crate::emoji::has(&c.layout.as_ref().unwrap_or(&layout).cta.text)
            || words.iter().any(|w| w.start >= c.start && w.start < c.end && crate::emoji::has(&w.text))
    }) || crate::emoji::has(&layout.cta.text)
        || translations.clips.values().flatten().any(|l| crate::emoji::has(&l.text))
        || translations.titles.values().any(|t| crate::emoji::has(&t.text));
    if has_emoji {
        crate::emoji::ensure();
    }

    // Files are numbered by position among all kept clips, so rendering
    // one clip doesn't renumber it.
    let all_kept: Vec<String> = clips.iter().filter(|c| c.keep).map(|c| c.id.clone()).collect();
    let number = |id: &str| all_kept.iter().position(|k| k == id).unwrap_or(0) + 1;
    // Only clips that changed are rendered; count just those.
    let todo: Vec<(usize, String, String, Vec<(u64, u64)>, u64)> = kept
        .iter()
        .filter_map(|&i| {
            let cl = clips[i].layout.as_ref().unwrap_or(&layout);
            let ranges = if clips[i].tighten_pauses {
                tighten_ranges(&words, clips[i].start, clips[i].end)
            } else {
                vec![(clips[i].start, clips[i].end)]
            };
            let (ass, tight_ms) = clip_ass(&words, &translations, &key_words, &clips[i], cl, &style, job, &ranges);
            let key = render_key(&clips[i], cl, &ass, &output);
            (!is_current(&clips[i], &key)).then_some((i, ass, key, ranges, tight_ms))
        })
        .collect();

    let total = todo.len();
    for (n, (i, ass, key, ranges, tight_ms)) in todo.into_iter().enumerate() {
        task.check()?;
        let clip = clips[i].clone();

        let report = |frac: f64, detail: &str| {
            let mut p = JobProgress::new(&job.id, Stage::Render);
            p.percent = Some(((n as f64 + frac) / total as f64 * 100.0).min(100.0));
            p.detail = Some(tr!("Clip {} of {total} · {detail}", "Clip {} de {total} · {detail}", n + 1));
            p.clip_id = Some(clip.id.clone());
            p.emit(app);
        };

        let work = work_root.join(&clip.id);
        fs::create_dir_all(&work).map_err(|e| e.to_string())?;
        fs::write(work.join("captions.ass"), &ass).map_err(|e| e.to_string())?;
        // libass loads the Google font from here (`fontsdir=fonts`).
        let fonts_dir = work.join("fonts");
        fs::create_dir_all(&fonts_dir).map_err(|e| e.to_string())?;
        if let Some(f) = &font_file {
            fs::copy(f, fonts_dir.join("caption.ttf")).map_err(|e| tr!("Could not copy the caption font: {e}", "No se pudo copiar la fuente de los subtítulos: {e}"))?;
        }
        if let Some(f) = crate::emoji::file().filter(|_| crate::emoji::has(&ass)) {
            fs::copy(f, fonts_dir.join(crate::emoji::FILE_NAME)).map_err(|e| tr!("Could not copy the emoji font: {e}", "No se pudo copiar la fuente de los emoji: {e}"))?;
        }
        let clip_layout = clips[i].layout.as_ref().unwrap_or(&layout);
        let overlays = layout::prepare(clip_layout, &work)?;

        // 1. The video for this clip, and where the clip starts inside it.
        // When the video is downloaded, that takes the first part of the
        // clip's progress and encoding the rest.
        let mut encode_from = 0.0;
        let (input, offset_ms) = match (&job.source, &job.video_path) {
            (_, Some(video)) => (PathBuf::from(video), clip.start),
            (Source::Url { url }, None) => match cached_section(&sections, clip.start, clip.end) {
                Some((path, from)) => (path, clip.start - from),
                None => {
                    // yt-dlp first asks the site for the video's address
                    // (several seconds), then the piece arrives.
                    report(0.0, &tr!("finding the video", "buscando el video"));
                    let from = clip.start.saturating_sub(MARGIN_MS);
                    let to = clip.end + MARGIN_MS;
                    let progress = |f: f64| report(f * DOWNLOAD_SHARE, &tr!("downloading video · {}%", "descargando video · {}%", (f * 100.0).round()));
                    let path = keep_section(download_section(task, url, from, to, &work, &progress)?, &sections, from, to)?;
                    encode_from = DOWNLOAD_SHARE;
                    (path, clip.start - from)
                }
            },
            (Source::File { .. }, None) => return Err(tr!("The source video is missing.", "Falta el video de origen.").into()),
        };

        // 2. Vertical video with captions, one heavy step at a time.
        let _heavy = tasks::heavy(task, 1.0, || report(encode_from, &tr!("waiting for memory: another job is using it", "esperando memoria: otro trabajo la está usando")))?;
        report(encode_from, &tr!("rendering", "renderizando"));
        let name = format!("{:02} - {}.mp4", number(&clip.id), safe_name(&clip.title, 70));
        let output = out_dir.join(&name);
        let tmp = work.join("output.mp4");
        let source_duration_ms = clip.end - clip.start;
        let duration_ms = tight_ms;
        // The end card holds the last frame for a few seconds after the clip.
        let page_path = (clip_layout.cta.enabled && clip_layout.cta.mode == "page" && !clip_layout.cta.page_image.is_empty())
            .then(|| Path::new(&clip_layout.cta.page_image))
            .filter(|p| p.is_file());
        let outro_video = page_path.filter(|p| is_video_path(p));
        let outro_probe = outro_video.and_then(|p| probe_media(&ffmpeg, p));
        let hold_ms = if let Some((ms, _, _)) = &outro_probe {
            *ms
        } else {
            cta::hold_ms(&clip_layout.cta)
        };
        let total_ms = duration_ms + hold_ms;
        let page_image = if outro_video.is_some() { None } else { page_path.filter(|_| hold_ms > 0) };
        let bg_idx = outro_video.or(page_image).map(|_| 1 + overlays.len());
        let main_probe = outro_video.and_then(|_| probe_media(&ffmpeg, &input));
        let main_has_audio = main_probe.as_ref().is_none_or(|(_, a, _)| *a);
        // The clip and the outro video are joined at the higher of their
        // frame rates, so a 60 fps part stays 60 (30 if neither reads).
        let join_fps = faster_rate(
            main_probe.and_then(|(_, _, f)| f),
            outro_probe.as_ref().and_then(|(_, _, f)| f.clone()),
        );
        let mut graph = hold_end(
            &layout::filter_tracked(clip_layout, clip.track.as_deref()),
            &clip_layout.cta,
            duration_ms,
            hold_ms,
            bg_idx,
            outro_probe.as_ref().map(|(_, a, _)| (main_has_audio, *a)),
            normalize_audio,
            &join_fps,
        );

        if clip_layout.progress_bar && duration_ms > 0 {
            graph = add_progress_bar(&graph, &clip_layout.progress_bar_color, duration_ms);
        }
        let tightened = ranges.len() > 1;
        if tightened {
            let prefix = tighten_filter(&ranges, clip.start);
            graph = format!("{prefix}{}", graph.replace("[0:v]", "[_tv]").replace("[0:a]", "[_ta]"));
        }
        // Hardware encoding when it works here; if it fails on this clip
        // (a driver hiccup), the clip is encoded again in software.
        let mut encoders = vec![encoder.clone()];
        if encoder != "libx264" {
            encoders.push("libx264".into());
        }
        let mut result = Ok(());
        for enc in &encoders {
            let mut cmd = tools::heavy_command(&ffmpeg);
            cmd.current_dir(&work) // so the ass filter gets a plain relative path
                .args(["-nostdin", "-y", "-v", "error", "-nostats", "-progress", "pipe:1"])
                .args(["-ss", &secs(offset_ms), "-t", &secs(source_duration_ms)])
                .arg("-i")
                .arg(&input);
            for image in &overlays {
                cmd.args(["-loop", "1", "-i"]).arg(image);
            }
            if let Some(vid) = outro_video {
                cmd.arg("-i").arg(vid);
            } else if let Some(bg) = page_image {
                cmd.args(["-loop", "1", "-i"]).arg(bg);
            }
            let af = if outro_probe.is_some() { None } else { audio_filter(duration_ms, hold_ms, normalize_audio) };
            // Tightened audio comes out of the filter graph, and ffmpeg won't
            // take `-af` on a graph's output: its filters go in the graph.
            let graph = match (&af, tightened) {
                (Some(af), true) => format!("{graph};[_ta]{af}[_taf]"),
                _ => graph.clone(),
            };
            cmd.args(["-t", &secs(total_ms)])
                .args(["-filter_complex", &graph]);
            if outro_probe.is_some() {
                cmd.args(["-map", "[v]", "-map", "[a]"]);
            } else if tightened {
                cmd.args(["-map", "[v]", "-map", if af.is_some() { "[_taf]" } else { "[_ta]" }]);
            } else {
                cmd.args(["-map", "[v]", "-map", "0:a?"]);
                if let Some(af) = &af {
                    cmd.args(["-af", af]);
                }
            }
            cmd
                .args(crate::system::encoder_args(enc, tools::heavy_threads(), &quality))
                .args(["-pix_fmt", "yuv420p"])
                .args(["-c:a", "aac", "-b:a", crate::system::audio_bitrate(&quality), "-movflags", "+faststart"])
                .arg(&tmp);
            let mut last_error = None;
            result = tasks::run(task, cmd, "ffmpeg", |line| {
                if let Some(us) = line.strip_prefix("out_time_us=").and_then(|v| v.parse::<u64>().ok()) {
                    let done = (us as f64 / 1000.0 / total_ms as f64).min(1.0);
                    report(encode_from + (ENCODE_END - encode_from) * done, &tr!("rendering", "renderizando"));
                } else if !line.contains('=') {
                    last_error = Some(line.to_string());
                }
            })
            .map_err(|e| e.with_detail(last_error.map(|l| tr!("Could not render \"{}\": {l}", "No se pudo renderizar \"{}\": {l}", clip.title))));
            match &result {
                Ok(()) | Err(StepError::Cancelled) => break,
                Err(StepError::Failed(_)) => {}
            }
        }
        result?;
        // ffmpeg is done; saving the file takes the rest of the clip's bar.
        report(ENCODE_END, &tr!("saving", "guardando"));
        fs::copy(&tmp, &output).map_err(|e| tr!("Could not save the clip: {e}", "No se pudo guardar el clip: {e}"))?;
        // A new title or number gives a new name: remove the old file.
        if let Some(old) = clip.output.as_deref().map(PathBuf::from).filter(|o| *o != output) {
            let _ = fs::remove_file(old);
        }
        let _ = fs::remove_dir_all(&work);

        let hook_enabled = clip_layout.hook.enabled;
        clips[i].output = Some(output.to_string_lossy().into_owned());
        clips[i].rendered_key = Some(key);
        scoring::save_clips(app, &job.id, &clips)?;
        let _ = export_cover(app, &job.id, &clips[i].id, hook_enabled);
        report(1.0, &tr!("done", "listo"));
    }
    let _ = fs::remove_dir_all(&work_root);
    Ok(note)
}

/// Export a 9:16 JPEG cover image (`<clip>_cover.jpg`) into the job's output folder.
pub fn export_cover(app: &AppHandle, job_id: &str, clip_id: &str, include_hook: bool) -> Result<String, String> {
    let job = jobs::load(app, job_id)?;
    let clips = scoring::load_clips(app, job_id)?;
    let clip = clips.iter().find(|c| c.id == clip_id).ok_or_else(|| tr!("Clip not found.", "Clip no encontrado."))?;
    let settings = settings::load(app).unwrap_or_default();
    let out_dir = output_dir(app, &settings, &job)?;
    let _ = app.asset_protocol_scope().allow_directory(&out_dir, true);
    let ffmpeg = tools::find_ffmpeg_with_captions().ok_or_else(tools::no_captions)?;

    let job_layout = jobs::layout_for(app, &job);
    let clip_layout = clip.layout.as_ref().unwrap_or(&job_layout);
    let style = settings.caption_style.clone().sanitized();
    let translations = translate::load(app, job_id);

    let dur = clip.end.saturating_sub(clip.start);
    let at_ms = clip.start + clip.cover_ms.unwrap_or(0).min(dur);
    let frame_path = frame(app, job_id, at_ms)?;

    let work = jobs::job_dir(app, job_id)?.join("cover_work").join(clip_id);
    let _ = fs::remove_dir_all(&work);
    fs::create_dir_all(&work).map_err(|e| e.to_string())?;
    let overlays = layout::prepare(clip_layout, &work)?;

    let mut ass = captions::build_keyed(&[], 0, 0, &style, &Default::default());
    if include_hook && clip_layout.hook.enabled {
        let mut hook_on = clip_layout.hook.clone();
        hook_on.seconds = 3;
        ass.push_str(&crate::hook::events(
            &hook_on,
            translate::hook_title(&job, &translations, clip),
            &style,
            3000,
        ));
    }
    let ass = crate::emoji::apply(&ass);
    fs::write(work.join("captions.ass"), ass).map_err(|e| e.to_string())?;

    let all_kept: Vec<String> = clips.iter().filter(|c| c.keep).map(|c| c.id.clone()).collect();
    let idx = all_kept.iter().position(|id| id == clip_id).map_or(1, |n| n + 1);
    let stem = format!("{:02} - {}", idx, safe_name(&clip.title, 70));
    let out_path = out_dir.join(format!("{stem}_cover.jpg"));

    let graph = layout::filter_tracked(clip_layout, None);
    let mut cmd = tools::command(&ffmpeg);
    cmd.current_dir(&work)
        .args(["-nostdin", "-y", "-v", "error"])
        .args(["-loop", "1", "-t", "1", "-i"])
        .arg(&frame_path);
    for img in &overlays {
        cmd.args(["-loop", "1", "-t", "1", "-i"]).arg(img);
    }
    cmd.args(["-filter_complex", &graph, "-map", "[v]", "-ss", "0.5", "-frames:v", "1", "-q:v", "2"])
        .arg(&out_path);
    let out = cmd.output().map_err(|e| tr!("Could not export cover: {e}", "No se pudo exportar la portada: {e}"))?;
    let _ = fs::remove_dir_all(&work);
    if !out.status.success() {
        return Err(tr!(
            "Could not export cover: {}",
            "No se pudo exportar la portada: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    Ok(out_path.to_string_lossy().into_owned())
}

/// Downloaded pieces of a VOD's video, kept so re-rendering (a new layout,
/// captions, a trim within the margin) doesn't download them again. Named
/// `<from>-<to>.mp4` in ms. Deleted with the job.
const SECTIONS_DIR: &str = "sections";

/// A kept piece of video that covers `start..end`, and where it starts.
fn cached_section(dir: &Path, start: u64, end: u64) -> Option<(PathBuf, u64)> {
    fs::read_dir(dir).ok()?.flatten().find_map(|e| {
        let path = e.path();
        let name = path.file_stem()?.to_str()?.to_string();
        let (from, to) = name.split_once('-')?;
        let (from, to) = (from.parse::<u64>().ok()?, to.parse::<u64>().ok()?);
        (path.extension()? == "mp4" && from <= start && end <= to).then_some((path, from))
    })
}

/// Move a finished download into the job's sections folder.
fn keep_section(downloaded: PathBuf, dir: &Path, from: u64, to: u64) -> Result<PathBuf, String> {
    fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let path = dir.join(format!("{from}-{to}.mp4"));
    fs::rename(&downloaded, &path)
        .or_else(|_| fs::copy(&downloaded, &path).map(|_| ()))
        .map_err(|e| tr!("Could not keep the clip's video: {e}", "No se pudo conservar el video del clip: {e}"))?;
    Ok(path)
}

/// Captions plus call to action for one clip.
fn clip_ass(
    words: &[transcribe::Word],
    translations: &translate::Translations,
    key_words: &crate::keywords::Picker,
    clip: &Clip,
    layout: &Layout,
    style: &captions::CaptionStyle,
    job: &Job,
    ranges: &[(u64, u64)],
) -> (String, u64) {
    // Translated words don't line up with the spoken ones: no key words.
    let keys = if translate::target(job).is_some() { Default::default() } else { key_words.for_clip(clip, words) };
    let words = translate::caption_words(job, translations, clip, words);
    let (words, keys, dur_ms) = remap_words_and_keys(&words, &keys, ranges, clip.start);
    let cap_ass = if clip.show_captions == Some(false) {
        captions::build_keyed(&[], 0, 0, style, &Default::default())
    } else {
        captions::build_keyed(&words, clip.start, clip.start + dur_ms, style, &keys)
    };
    let ass = cap_ass
        + &cta::events(&layout.cta, dur_ms, job.language.as_deref())
        + &crate::hook::events(&layout.hook, translate::hook_title(job, translations, clip), style, dur_ms)
        + &crate::watermark::events(&layout.watermark, dur_ms);
    (crate::emoji::apply(&ass), dur_ms)
}

const MIN_PAUSE_MS: u64 = 1500;
const PAUSE_PAD_MS: u64 = 200;

/// Find contiguous active-speech ranges in `start..end`, cutting pauses > `MIN_PAUSE_MS`.
fn tighten_ranges(words: &[transcribe::Word], start: u64, end: u64) -> Vec<(u64, u64)> {
    let mut segs: Vec<(u64, u64)> = words
        .iter()
        .filter(|w| w.end > start && w.start < end)
        .map(|w| (w.start.saturating_sub(PAUSE_PAD_MS).max(start), (w.end + PAUSE_PAD_MS).min(end)))
        .collect();
    if segs.is_empty() {
        return vec![(start, end)];
    }
    let mut merged: Vec<(u64, u64)> = Vec::new();
    for (s, e) in segs.drain(..) {
        if let Some(last) = merged.last_mut() {
            if s <= last.1 + MIN_PAUSE_MS {
                last.1 = last.1.max(e);
                continue;
            }
        }
        merged.push((s, e));
    }
    let total: u64 = merged.iter().map(|(s, e)| e - s).sum();
    if merged.len() <= 1 || end.saturating_sub(start).saturating_sub(total) < 500 {
        vec![(start, end)]
    } else {
        merged
    }
}

/// Map words and key-word timestamps from source clock into the tightened timeline starting at `clip_start`.
fn remap_words_and_keys(
    words: &[transcribe::Word],
    keys: &std::collections::BTreeSet<u64>,
    ranges: &[(u64, u64)],
    clip_start: u64,
) -> (Vec<transcribe::Word>, std::collections::BTreeSet<u64>, u64) {
    if ranges.len() <= 1 {
        let dur = ranges.first().map_or(0, |(s, e)| e.saturating_sub(*s));
        return (words.to_vec(), keys.clone(), dur);
    }
    let mut out_words = Vec::new();
    let mut out_keys = std::collections::BTreeSet::new();
    let mut acc = 0u64;
    for &(rs, re) in ranges {
        for w in words.iter().filter(|w| w.start >= rs && w.start < re) {
            let ns = clip_start + acc + (w.start - rs);
            let ne = clip_start + acc + (w.end.min(re) - rs);
            if keys.contains(&w.start) {
                out_keys.insert(ns);
            }
            out_words.push(transcribe::Word { start: ns, end: ne.max(ns), text: w.text.clone() });
        }
        acc += re - rs;
    }
    (out_words, out_keys, acc)
}

/// Filter prefix that cuts `ranges` out of `[0:v]` and `[0:a]` into `[_tv]` and `[_ta]`.
fn tighten_filter(ranges: &[(u64, u64)], clip_start: u64) -> String {
    let n = ranges.len();
    let v_splits: String = (0..n).map(|i| format!("[_ts{i}]")).collect();
    let a_splits: String = (0..n).map(|i| format!("[_as{i}]")).collect();
    let mut s = format!("[0:v]split={n}{v_splits};[0:a]asplit={n}{a_splits};");
    let mut inputs = String::new();
    for (i, &(rs, re)) in ranges.iter().enumerate() {
        let st = secs(rs - clip_start);
        let en = secs(re - clip_start);
        s += &format!("[_ts{i}]trim=start={st}:end={en},setpts=PTS-STARTPTS[_tv{i}];[_as{i}]atrim=start={st}:end={en},asetpts=PTS-STARTPTS[_ta{i}];");
        inputs += &format!("[_tv{i}][_ta{i}]");
    }
    s += &format!("{inputs}concat=n={n}:v=1:a=1[_tv][_ta];");
    s
}

fn audio_filter(duration_ms: u64, hold_ms: u64, normalize: bool) -> Option<String> {
    let mut parts = Vec::new();
    if normalize {
        parts.push("loudnorm=I=-14:TP=-1.5:LRA=11".to_string());
        parts.push("afade=t=in:st=0:d=0.050".to_string());
    }
    if hold_ms > 0 {
        let fade = duration_ms.min(250);
        parts.push(format!("afade=t=out:st={}:d={},apad", secs(duration_ms - fade), secs(fade)));
    } else if normalize {
        let fade = duration_ms.min(50);
        parts.push(format!("afade=t=out:st={}:d={}", secs(duration_ms - fade), secs(fade)));
    }
    (!parts.is_empty()).then(|| parts.join(","))
}

/// Overlay a thin 0->100% progress bar at the bottom of `[v]`.
fn add_progress_bar(graph: &str, color_hex: &str, duration_ms: u64) -> String {
    let hex = color_hex.trim().strip_prefix('#').unwrap_or("ff2a85");
    let hex = if hex.len() == 6 && hex.bytes().all(|b| b.is_ascii_hexdigit()) { hex } else { "ff2a85" };
    let dur_s = secs(duration_ms.max(100));
    let base = graph.strip_suffix("[v]").unwrap_or(graph);
    format!(
        "{base}[_vp];color=c=0x{hex}@0.92:s=1080x10[_pbar];[_vp][_pbar]overlay=x='-W*(1-min(t/{dur_s},1))':y=H-10:shortest=1[v]"
    )
}

/// Whether `path` has a video file extension.
fn is_video_path(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| matches!(e.to_ascii_lowercase().as_str(), "mp4" | "mov" | "mkv" | "webm" | "m4v"))
}

/// Probe a media file's `(duration_ms, has_audio, frame_rate)` via
/// `ffmpeg -i` (the frame rate as ffmpeg prints it: "60", "59.94").
fn probe_media(ffmpeg: &Path, path: &Path) -> Option<(u64, bool, Option<String>)> {
    let out = tools::command(ffmpeg).arg("-i").arg(path).output().ok()?;
    let text = String::from_utf8_lossy(&out.stderr);
    let dur_ms = text.lines().find_map(|l| {
        let rest = l.trim().strip_prefix("Duration:")?.trim();
        let ts = rest.split(',').next()?.trim();
        let mut parts = ts.split(':');
        let h: f64 = parts.next()?.parse().ok()?;
        let m: f64 = parts.next()?.parse().ok()?;
        let s: f64 = parts.next()?.parse().ok()?;
        Some(((h * 3600.0 + m * 60.0 + s) * 1000.0).round() as u64)
    })?;
    let has_audio = text.lines().any(|l| l.contains("Stream #") && l.contains("Audio:"));
    Some((dur_ms.max(500), has_audio, frame_rate(&text)))
}

/// The first video stream's frame rate in `ffmpeg -i` output.
fn frame_rate(text: &str) -> Option<String> {
    let line = text.lines().find(|l| l.contains("Stream #") && l.contains("Video:"))?;
    line.split(',').find_map(|part| {
        let n = part.trim().strip_suffix(" fps")?;
        n.parse::<f64>().ok().filter(|f| *f >= 10.0 && *f <= 120.0).map(|_| n.to_string())
    })
}

/// The higher of two frame rates, "30" when neither is known.
fn faster_rate(a: Option<String>, b: Option<String>) -> String {
    let rate = |r: &Option<String>| r.as_deref().and_then(|v| v.parse::<f64>().ok()).unwrap_or(0.0);
    let best = if rate(&b) > rate(&a) { b } else { a };
    best.unwrap_or_else(|| "30".into())
}

/// Output settings that change the rendered file.
struct Output<'a> {
    normalize_audio: bool,
    quality: &'a str,
}

/// Freeze the last frame (or swap to the full-page background / outro video in
/// `page` mode) for `hold_ms` before the captions/CTA are drawn.
fn hold_end(
    graph: &str,
    cta: &cta::Cta,
    duration_ms: u64,
    hold_ms: u64,
    bg_idx: Option<usize>,
    outro_audio: Option<(bool, bool)>,
    normalize: bool,
    join_fps: &str,
) -> String {
    if hold_ms == 0 {
        return graph.to_string();
    }
    if let (Some(idx), Some((main_a, outro_a))) = (bg_idx, outro_audio) {
        let dur_s = secs(duration_ms);
        let hold_s = secs(hold_ms);
        let norm = if normalize { ",loudnorm=I=-14:TP=-1.5:LRA=11" } else { "" };
        let a_main = if main_a {
            format!("[0:a]aresample=48000,aformat=channel_layouts=stereo{norm}[_am];")
        } else {
            format!("anullsrc=r=48000:cl=stereo:d={dur_s}[_am];")
        };
        let a_outro = if outro_a {
            format!("[{idx}:a]aresample=48000,aformat=channel_layouts=stereo[_ao];")
        } else {
            format!("anullsrc=r=48000:cl=stereo:d={hold_s}[_ao];")
        };
        let tail = format!(
            ",fps={join_fps},setsar=1,format=yuv420p[_vm];[{idx}:v]scale=1080:1920:force_original_aspect_ratio=increase,crop=1080:1920,fps={join_fps},setsar=1,format=yuv420p[_vo];{a_main}{a_outro}[_vm][_am][_vo][_ao]concat=n=2:v=1:a=1[_vcat][a];[_vcat]ass=captions.ass"
        );
        return graph.replacen(",ass=captions.ass", &tail, 1);
    }
    let tpad = format!(",tpad=stop_mode=clone:stop_duration={}", secs(hold_ms));
    let tail = if cta.mode == "page" {
        let dur_s = secs(duration_ms);
        if let Some(idx) = bg_idx {
            format!(
                "{tpad}[_pre];[{idx}:v]scale=1080:1920:force_original_aspect_ratio=increase,crop=1080:1920,setsar=1[_ctabg];[_pre][_ctabg]overlay=0:0:enable='gte(t,{dur_s})':shortest=1,ass=captions.ass"
            )
        } else {
            let hex = cta.page_bg.trim().strip_prefix('#').filter(|h| h.len() == 6 && h.chars().all(|c| c.is_ascii_hexdigit())).unwrap_or("111216");
            format!("{tpad},drawbox=x=0:y=0:w=1080:h=1920:color=0x{hex}:t=fill:enable='gte(t,{dur_s})',ass=captions.ass")
        }
    } else {
        format!("{tpad},ass=captions.ass")
    };
    graph.replacen(",ass=captions.ass", &tail, 1)
}

/// Rendered with exactly these settings, and the file is still there.
fn is_current(clip: &Clip, key: &str) -> bool {
    clip.rendered_key.as_deref() == Some(key) && clip.output.as_deref().is_some_and(|o| Path::new(o).is_file())
}

/// Ids of the kept clips in `clips` that a render would (re)make: never
/// rendered, or edited, or the layout, call to action or caption style
/// changed since.
pub fn outdated(app: &AppHandle, id: &str, clips: &[Clip]) -> Result<Vec<String>, String> {
    let job = jobs::load(app, id)?;
    let settings = settings::load(app).unwrap_or_default();
    let style = settings.caption_style.clone().sanitized();
    let layout = jobs::layout_for(app, &job);
    let words = transcribe::collapse_repeats(transcribe::load(app, id)?.words);
    let translations = translate::load(app, id);
    let key_words = crate::keywords::Picker::load(app, id);
    Ok(clips
        .iter()
        .filter(|c| c.keep)
        .filter(|c| {
            let cl = c.layout.as_ref().unwrap_or(&layout);
            let ranges = if c.tighten_pauses {
                tighten_ranges(&words, c.start, c.end)
            } else {
                vec![(c.start, c.end)]
            };
            let (ass, _) = clip_ass(&words, &translations, &key_words, c, cl, &style, &job, &ranges);
            let output = Output { normalize_audio: settings.normalize_audio, quality: &settings.render_quality };
            !is_current(c, &render_key(c, cl, &ass, &output))
        })
        .map(|c| c.id.clone())
        .collect())
}

/// A cached video segment for playing a clip in Review.
#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ClipVideo {
    pub path: String,
    pub offset_ms: u64,
    pub duration_ms: u64,
}

/// A playable video segment for `start..end`, cached in `sections/` so
/// rendering reuses it.
pub fn clip_video(app: &AppHandle, id: &str, start: u64, end: u64) -> Result<ClipVideo, String> {
    let job = jobs::load(app, id)?;
    let sections = jobs::job_dir(app, id)?.join(SECTIONS_DIR);
    fs::create_dir_all(&sections).map_err(|e| e.to_string())?;
    let duration_ms = end.saturating_sub(start).max(1000);
    if let Some((path, from)) = cached_section(&sections, start, end) {
        return Ok(ClipVideo { path: path.to_string_lossy().into_owned(), offset_ms: start - from, duration_ms });
    }
    let from = start.saturating_sub(MARGIN_MS);
    let to = end + MARGIN_MS;
    match (&job.source, &job.video_path) {
        (_, Some(video)) => {
            let ffmpeg = tools::find_binary("ffmpeg").ok_or_else(|| tools::missing("ffmpeg"))?;
            let out = sections.join(format!("{from}-{to}.mp4"));
            let tmp = sections.join(format!("tmp-{from}-{to}.mp4"));
            let res = tools::command(&ffmpeg)
                .args(["-nostdin", "-y", "-v", "error", "-ss", &secs(from), "-t", &secs(to - from)])
                .arg("-i")
                .arg(video)
                .args(["-c", "copy", "-movflags", "+faststart"])
                .arg(&tmp)
                .output()
                .map_err(|e| tr!("Could not start FFmpeg: {e}", "No se pudo iniciar FFmpeg: {e}"))?;
            if !res.status.success() || !tmp.is_file() {
                let _ = fs::remove_file(&tmp);
                let msg = String::from_utf8_lossy(&res.stderr);
                return Err(tr!("Could not prepare video preview: {}", "No se pudo preparar la vista previa de video: {}", msg.lines().last().unwrap_or("unknown error")));
            }
            fs::rename(&tmp, &out).map_err(|e| e.to_string())?;
            Ok(ClipVideo { path: out.to_string_lossy().into_owned(), offset_ms: start - from, duration_ms })
        }
        (Source::Url { url }, None) => {
            let work = sections.join(format!("dl-{from}-{to}"));
            fs::create_dir_all(&work).map_err(|e| e.to_string())?;
            let path = download_section(&Task::default(), url, from, to, &work, &|_| {})
                .and_then(|p| Ok(keep_section(p, &sections, from, to)?))
                .map_err(|e| {
                    let _ = fs::remove_dir_all(&work);
                    match e {
                        StepError::Failed(m) => m,
                        StepError::Cancelled => tr!("cancelled", "cancelado"),
                    }
                })?;
            let _ = fs::remove_dir_all(&work);
            Ok(ClipVideo { path: path.to_string_lossy().into_owned(), offset_ms: start - from, duration_ms })
        }
        (Source::File { .. }, None) => Err(tr!("The source video is missing.", "Falta el video de origen.").into()),
    }
}

/// A frame of the stream at `at_ms`, for drawing the facecam box. Cached in
/// the job's `frames/` folder.
pub fn frame(app: &AppHandle, id: &str, at_ms: u64) -> Result<String, String> {
    let job = jobs::load(app, id)?;
    let dir = jobs::job_dir(app, id)?.join("frames");
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let out = dir.join(format!("{at_ms}.jpg"));
    if out.is_file() {
        return Ok(out.to_string_lossy().into_owned());
    }
    let ffmpeg = tools::find_binary("ffmpeg").ok_or_else(|| tools::missing("ffmpeg"))?;
    let work = dir.join(format!("tmp-{at_ms}"));
    let (input, offset_ms) = match (&job.source, &job.video_path) {
        (_, Some(video)) => (PathBuf::from(video), at_ms),
        (Source::Url { .. }, None) if cached_section(&dir.with_file_name(SECTIONS_DIR), at_ms, at_ms + 1000).is_some() => {
            let (path, from) = cached_section(&dir.with_file_name(SECTIONS_DIR), at_ms, at_ms + 1000).unwrap();
            (path, at_ms - from)
        }
        (Source::Url { url }, None) => {
            fs::create_dir_all(&work).map_err(|e| e.to_string())?;
            let got = download_section(&Task::default(), url, at_ms, at_ms + 3_000, &work, &|_| {});
            match got {
                Ok(p) => (p, 500),
                Err(e) => {
                    let _ = fs::remove_dir_all(&work);
                    let why = match e {
                        StepError::Failed(m) => m,
                        StepError::Cancelled => tr!("cancelled", "cancelado"),
                    };
                    return Err(tr!("Could not get a frame of the video: {why}", "No se pudo obtener un cuadro del video: {why}"));
                }
            }
        }
        (Source::File { .. }, None) => return Err(tr!("The source video is missing.", "Falta el video de origen.").into()),
    };
    let tmp = dir.join(format!("{at_ms}.tmp.jpg"));
    let result = tools::command(&ffmpeg)
        .args(["-nostdin", "-y", "-v", "error", "-ss", &secs(offset_ms)])
        .arg("-i")
        .arg(&input)
        .args(["-frames:v", "1", "-vf", "scale='min(1280,iw)':-2", "-q:v", "3", "-f", "image2"])
        .arg(&tmp)
        .output();
    let _ = fs::remove_dir_all(&work);
    let result = result.map_err(|e| tr!("Could not start FFmpeg: {e}", "No se pudo iniciar FFmpeg: {e}"))?;
    if !result.status.success() || !tmp.is_file() {
        let _ = fs::remove_file(&tmp);
        let msg = String::from_utf8_lossy(&result.stderr);
        return Err(tr!("Could not get a frame: {}", "No se pudo obtener un cuadro: {}", msg.lines().last().unwrap_or("unknown error")));
    }
    fs::rename(&tmp, &out).map_err(|e| e.to_string())?;
    Ok(out.to_string_lossy().into_owned())
}

/// Download just `from..to` (ms) of the VOD's video, up to 1440p (more
/// detail for layouts that crop a part of the frame and scale it up).
/// Tried again once if it fails and a newer yt-dlp is installed meanwhile.
/// `progress` gets how much of the piece has arrived (0 to 1).
/// A refusal from the video site (HTTP 403, 429, 5xx) is often brief, and
/// a new yt-dlp run asks for fresh stream links: that's also tried once.
fn download_section(task: &Task, url: &str, from: u64, to: u64, work: &Path, progress: &(dyn Fn(f64) + Sync)) -> Result<PathBuf, StepError> {
    match download_section_once(task, url, from, to, work, progress) {
        Err(StepError::Failed(_)) if crate::ytdlp::update_after_failure() => {
            download_section_once(task, url, from, to, work, progress)
        }
        Err(StepError::Failed(msg)) if msg.starts_with(&site_refused()) => {
            for _ in 0..30 {
                task.check()?;
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
            download_section_once(task, url, from, to, work, progress)
        }
        other => other,
    }
}

/// Start of the message for a download the video site refused.
fn site_refused() -> String {
    tr!("The video site refused to send this part of the video", "El sitio de video se negó a enviar esta parte del video")
}

/// The HTTP status in an ffmpeg error: its own line ("HTTP error 403
/// Forbidden", "Server returned 403 Forbidden") or its exit code, which on
/// Windows is ffmpeg's AVERROR for that status (yt-dlp says "ffmpeg exited
/// with code 3436169992": -0x333034F8, the tag 0xF8 '4' '0' '3').
fn http_status(line: &str) -> Option<u16> {
    let status = |text: &str| {
        let code = text.split_whitespace().next()?.parse::<u16>().ok()?;
        (400..600).contains(&code).then_some(code)
    };
    for marker in ["HTTP error ", "Server returned "] {
        if let Some(rest) = line.split(marker).nth(1) {
            if let Some(code) = status(rest) {
                return Some(code);
            }
        }
    }
    let code = line.split("exited with code ").nth(1)?.split(|c: char| !c.is_ascii_digit() && c != '-').next()?;
    let code = code.parse::<i64>().ok()? as u32 as i32;
    let tag = code.checked_neg()?.to_le_bytes();
    if tag[0] != 0xF8 || !tag[1..].iter().all(|b| b.is_ascii_digit() || *b == b'X') {
        return None;
    }
    // ffmpeg names some statuses exactly (400, 401, 403, 404) and the rest
    // by class ("4XX", "5XX").
    let text: String = tag[1..].iter().map(|&b| b as char).collect();
    text.parse().ok().or(match tag[1] {
        b'4' => Some(400),
        b'5' => Some(500),
        _ => None,
    })
}

/// What to tell the user when the video site answers `status`.
fn refused_message(status: u16) -> String {
    let why = match status {
        403 => tr!(
            "it answered \"forbidden\" (HTTP 403). The stream links it gives expire, and sites sometimes block downloads for a while.",
            "respondió \"prohibido\" (HTTP 403). Los enlaces del stream que da caducan, y a veces los sitios bloquean las descargas por un tiempo."
        ),
        429 => tr!("it says there were too many requests (HTTP 429).", "dice que hubo demasiadas solicitudes (HTTP 429)."),
        500..=599 => tr!("it had a problem on its side (HTTP {status}).", "tuvo un problema de su lado (HTTP {status})."),
        _ => tr!("it answered with HTTP {status}.", "respondió con HTTP {status}."),
    };
    tr!(
        "{}: {why} Try again in a few minutes. If it keeps happening, check for a yt-dlp update in Settings → Tools, or check that the VOD is still public.",
        "{}: {why} Inténtalo de nuevo en unos minutos. Si sigue pasando, busca una actualización de yt-dlp en Ajustes → Herramientas, o revisa que el VOD siga siendo público.",
        site_refused()
    )
}

/// The `time=` of an ffmpeg progress line, in ms. yt-dlp has ffmpeg fetch
/// a section, and it starts at the keyframe before it: negative times are
/// that lead-in, counted as 0.
fn ffmpeg_time_ms(line: &str) -> Option<u64> {
    let t = line.split("time=").nth(1)?.split_whitespace().next()?;
    if t.starts_with('-') {
        return Some(0);
    }
    let mut parts = t.split(':');
    let (h, m, s) = (parts.next()?.parse::<f64>().ok()?, parts.next()?.parse::<f64>().ok()?, parts.next()?.parse::<f64>().ok()?);
    Some(((h * 3600.0 + m * 60.0 + s) * 1000.0) as u64)
}

fn download_section_once(task: &Task, url: &str, from: u64, to: u64, work: &Path, progress: &(dyn Fn(f64) + Sync)) -> Result<PathBuf, StepError> {
    let ytdlp = tools::find_binary("yt-dlp").ok_or_else(|| tools::missing("yt-dlp"))?;
    let mut cmd = tools::command(&ytdlp);
    cmd.args(["--no-playlist", "--no-part", "--concurrent-fragments", "8"])
        .args(["-f", "bv*[height<=1440]+ba/b[height<=1440]/bv*+ba/b"])
        .args(["--merge-output-format", "mp4"])
        .arg("--download-sections")
        .arg(format!("*{}-{}", secs(from), secs(to)))
        .arg("-o")
        .arg(work.join("source.%(ext)s"));
    if let Some(ffmpeg) = tools::find_binary("ffmpeg") {
        cmd.arg("--ffmpeg-location").arg(ffmpeg);
    }
    cmd.arg("--").arg(url).env("PYTHONUTF8", "1").env("PYTHONIOENCODING", "utf-8");
    let mut last_error = None;
    let mut refused = None;
    tasks::run(task, cmd, "yt-dlp", |line| {
        if let Some(t) = ffmpeg_time_ms(line) {
            progress((t as f64 / (to - from).max(1) as f64).min(1.0));
        }
        if let Some(e) = line.strip_prefix("ERROR:") {
            last_error = Some(e.trim().to_string());
        }
        // ffmpeg's own HTTP error line comes before yt-dlp's "ffmpeg exited
        // with code …", which alone says nothing to the user.
        if let Some(status) = http_status(line) {
            refused = Some(status);
        }
    })
    .map_err(|e| e.with_detail(refused.map(refused_message).or(last_error)))?;
    let path = work.join("source.mp4");
    if path.is_file() { Ok(path) } else { Err("yt-dlp finished but the clip's video is missing.".into()) }
}

/// The output folder for this job: <setting or Movies/Clipper>/<stream title>.
fn output_dir(app: &AppHandle, settings: &settings::Settings, job: &Job) -> Result<PathBuf, String> {
    let base = if settings.output_dir.trim().is_empty() {
        app.path().video_dir().map_err(|e| e.to_string())?.join("CutStream")
    } else {
        PathBuf::from(settings.output_dir.trim())
    };
    let title = job.title.as_deref().unwrap_or("Clips");
    let dir = base.join(safe_name(title, 60));
    fs::create_dir_all(&dir).map_err(|e| tr!("Could not create the output folder: {e}", "No se pudo crear la carpeta de salida: {e}"))?;
    Ok(dir)
}

/// A file or folder name that works on macOS and Windows.
fn safe_name(text: &str, max_chars: usize) -> String {
    let cleaned: String = text
        .chars()
        .map(|c| if matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') || c.is_control() { ' ' } else { c })
        .collect();
    let collapsed = cleaned.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut name: String = collapsed.chars().take(max_chars).collect();
    // Windows rejects names ending in a dot or space.
    name = name.trim_end_matches(['.', ' ']).to_string();
    if name.is_empty() { "Clip".into() } else { name }
}

/// Changes when anything that affects the rendered file changes.
fn render_key(clip: &Clip, layout: &Layout, ass: &str, output: &Output) -> String {
    let mut h = DefaultHasher::new();
    let layout = serde_json::to_string(layout).unwrap_or_default();
    let track = serde_json::to_string(&clip.track).unwrap_or_default();
    (clip.start, clip.end, layout, ass, track, clip.show_captions, clip.tighten_pauses, output.normalize_audio).hash(&mut h);
    // Only when changed from the defaults, so clips rendered before these
    // settings existed stay current.
    if output.quality != "standard" {
        output.quality.hash(&mut h);
    }
    format!("{:016x}", h.finish())
}

/// 2219410 ms → "2219.410"
fn secs(ms: u64) -> String {
    format!("{}.{:03}", ms / 1000, ms % 1000)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_ffmpeg_section_progress() {
        let line = "frame=  418 fps= 69 q=-1.0 size=    3584KiB time=00:00:02.19 bitrate=13382.2kbits/s speed=0.363x";
        assert_eq!(ffmpeg_time_ms(line), Some(2190));
        assert_eq!(ffmpeg_time_ms("frame=    1 fps=0.0 size=       0KiB time=-00:00:04.86 bitrate=N/A"), Some(0));
        assert_eq!(ffmpeg_time_ms("frame= 893 Lsize= 7161KiB time=01:02:03.50 bitrate=5858.5kbits/s"), Some(3_723_500));
        assert_eq!(ffmpeg_time_ms("[download] Destination: source.mp4"), None);
    }

    #[test]
    fn reads_the_http_status_of_a_refused_download() {
        assert_eq!(http_status("ERROR: ffmpeg exited with code 3436169992"), Some(403));
        assert_eq!(http_status("ERROR: ffmpeg exited with code -858797304"), Some(403));
        assert_eq!(http_status("[https @ 0000020c5a] HTTP error 403 Forbidden"), Some(403));
        assert_eq!(http_status("Server returned 404 Not Found"), Some(404));
        // AVERROR_HTTP_OTHER_4XX and _SERVER_ERROR: "4XX", "5XX".
        assert_eq!(http_status("ffmpeg exited with code 2812791560"), Some(400));
        assert_eq!(http_status("ffmpeg exited with code 2812791304"), Some(500));
        assert_eq!(http_status("ffmpeg exited with code 1"), None);
        assert_eq!(http_status("frame= 418 fps= 69 time=00:00:02.19"), None);
        assert!(refused_message(403).starts_with(&site_refused()));
    }

    #[test]
    fn holds_the_last_frame_before_the_captions() {
        let l = Layout { kind: "stacked".into(), ..Layout::default() };
        let g = layout::filter(&l);
        let end = cta::Cta { mode: "end".into(), ..cta::Cta::default() };
        assert_eq!(hold_end(&g, &end, 10_000, 0, None, None, false, "30"), g);
        assert!(hold_end(&g, &end, 10_000, 3000, None, None, false, "30").ends_with("vstack,tpad=stop_mode=clone:stop_duration=3.000,ass=captions.ass:fontsdir=fonts[v]"));
        let page = cta::Cta { mode: "page".into(), page_bg: "#112233".into(), ..cta::Cta::default() };
        assert!(hold_end(&g, &page, 10_000, 3000, None, None, false, "30").contains("drawbox=x=0:y=0:w=1080:h=1920:color=0x112233:t=fill:enable='gte(t,10.000)'"));
        assert!(hold_end(&g, &page, 10_000, 3000, Some(2), None, false, "30").contains("[2:v]scale=1080:1920:force_original_aspect_ratio=increase,crop=1080:1920,setsar=1[_ctabg]"));
        assert!(hold_end(&g, &page, 10_000, 3000, Some(2), Some((true, true)), true, "30").contains("loudnorm=I=-14"));
    }

    #[test]
    fn tightens_long_pauses_and_remaps_words() {
        let w = |s: u64, e: u64, t: &str| transcribe::Word { start: s, end: e, text: t.into() };
        let words = [w(1000, 1500, "hola"), w(5000, 5500, "bro")];
        let ranges = tighten_ranges(&words, 0, 7000);
        assert_eq!(ranges, vec![(800, 1700), (4800, 5700)]);
        let keys = std::collections::BTreeSet::from([5000]);
        let (rw, rk, dur) = remap_words_and_keys(&words, &keys, &ranges, 0);
        assert_eq!(dur, 1800);
        assert_eq!(rw[0].start, 200);
        assert_eq!(rw[1].start, 1100);
        assert!(rk.contains(&1100));
        assert!(tighten_filter(&ranges, 0).contains("concat=n=2:v=1:a=1[_tv][_ta]"));
    }

    #[test]
    fn makes_safe_file_names() {
        assert_eq!(safe_name("T-3 Ep. #079 | !s | !sr: ¿qué?", 60), "T-3 Ep. #079 !s !sr ¿qué");
        assert_eq!(safe_name("a/b\\c", 60), "a b c");
        assert_eq!(safe_name("...", 60), "Clip");
        assert_eq!(safe_name("Hola mundo.", 60), "Hola mundo");
        assert_eq!(safe_name("abcdef", 3), "abc");
    }

    #[test]
    fn reads_frame_rates() {
        let text = "  Stream #0:0: Video: h264 (High), yuv420p, 1920x1080, 6000 kb/s, 59.94 fps, 59.94 tbr, 90k tbn\n  Stream #0:1: Audio: aac, 48000 Hz";
        assert_eq!(frame_rate(text).as_deref(), Some("59.94"));
        assert_eq!(frame_rate("  Stream #0:0: Video: h264, 1080x1920, 60 fps, 60 tbr").as_deref(), Some("60"));
        assert_eq!(frame_rate("  Stream #0:0: Audio: aac"), None);
        assert_eq!(faster_rate(Some("30".into()), Some("60".into())), "60");
        assert_eq!(faster_rate(Some("59.94".into()), Some("30".into())), "59.94");
        assert_eq!(faster_rate(None, Some("60".into())), "60");
        assert_eq!(faster_rate(None, None), "30");
        let g = "[0:v]scale=1080:1920,ass=captions.ass:fontsdir=fonts[v]";
        let end = cta::Cta { enabled: true, ..Default::default() };
        assert!(hold_end(g, &end, 10_000, 3000, Some(1), Some((true, true)), false, "59.94").contains("fps=59.94,setsar=1,format=yuv420p[_vo]"));
    }

    #[test]
    fn formats_seconds_for_ffmpeg() {
        assert_eq!(secs(2_219_410), "2219.410");
        assert_eq!(secs(5_000), "5.000");
    }

    #[test]
    fn finds_a_kept_section_that_covers_the_clip() {
        let dir = std::env::temp_dir().join(format!("clipper-sections-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("95000-140000.mp4"), b"x").unwrap();
        fs::write(dir.join("notes.txt"), b"x").unwrap();
        assert_eq!(cached_section(&dir, 100_000, 135_000).map(|(_, f)| f), Some(95_000));
        // Trimmed past the margin: needs a new download.
        assert!(cached_section(&dir, 90_000, 135_000).is_none());
        assert!(cached_section(&dir.join("missing"), 0, 1).is_none());
        let _ = fs::remove_dir_all(&dir);
    }
}
