// Third-party software and content, for Settings → About. The same list is
// in src-tauri/licenses/THIRD-PARTY-NOTICES.txt, shipped with the app: keep
// both in step.

export interface Notice {
  name: string;
  license: string;
  /** Where it's from, or its license. */
  url: string;
  note?: string;
  /** Words of `note` shown as a link. */
  noteLink?: { text: string; url: string };
  /** Source code, for GPL software. */
  source?: string;
}

export const SHIPPED: Notice[] = [
  {
    name: "FFmpeg 9.1",
    license: "GPL-3.0-or-later",
    url: "https://ffmpeg.org",
    note: "Cuts, lays out and encodes clips and draws the captions. Built by Martin Riedl (macOS) and BtbN (Windows).",
    source: "https://ffmpeg.org/download.html",
  },
  {
    name: "yt-dlp",
    license: "The Unlicense",
    url: "https://github.com/yt-dlp/yt-dlp",
    note: "Downloads streams and lists channels. Includes Python and other libraries, each under its own license. Newer releases may be downloaded from its GitHub page.",
    noteLink: { text: "GitHub page", url: "https://github.com/yt-dlp/yt-dlp/releases" },
  },
  { name: "whisper.cpp", license: "MIT", url: "https://github.com/ggml-org/whisper.cpp", note: "Transcribes speech." },
  {
    name: "llama.cpp",
    license: "MIT",
    url: "https://github.com/ggml-org/llama.cpp",
    note: "Runs the local AI. On Windows it's the Vulkan build, which uses the GPU through the Vulkan driver already installed (no Vulkan files are included), with the LLVM OpenMP runtime (Apache-2.0 with LLVM exceptions).",
  },
  {
    name: "Microsoft Visual C++ Redistributable",
    license: "Microsoft license terms",
    url: "https://learn.microsoft.com/cpp/windows/latest-supported-vc-redist",
    note: "Windows only, installed if missing.",
  },
];

export const DOWNLOADED: Notice[] = [
  { name: "Whisper speech models (OpenAI)", license: "MIT", url: "https://huggingface.co/ggerganov/whisper.cpp" },
  {
    name: "whisper.cpp CUDA build",
    license: "MIT; NVIDIA CUDA Toolkit EULA",
    url: "https://github.com/ggml-org/whisper.cpp/releases",
    note: "Windows with an NVIDIA GPU only: transcribes on the GPU. Includes NVIDIA's CUDA runtime libraries (CUDA Runtime, cuBLAS, NVRTC) under the CUDA EULA. NVIDIA and CUDA are trademarks of NVIDIA Corporation.",
    noteLink: { text: "CUDA EULA", url: "https://docs.nvidia.com/cuda/eula/index.html" },
  },
  { name: "Silero VAD", license: "MIT", url: "https://github.com/snakers4/silero-vad" },
  {
    name: "Qwen3 Instruct 2507 models (Alibaba Qwen)",
    license: "Apache-2.0",
    url: "https://huggingface.co/Qwen",
    note: "The local AI; GGUF files by Unsloth.",
  },
  {
    name: "Google Fonts",
    license: "OFL-1.1, Apache-2.0 or UFL",
    url: "https://fonts.google.com",
    note: "Each font's license is on its page. Downloaded only when picked.",
  },
];

export const BUILT_IN: Notice[] = [
  {
    name: "Simple Icons",
    license: "CC0-1.0",
    url: "https://simpleicons.org",
    note: "Platform logos; they are trademarks of their owners, used only to name the platforms.",
  },
  {
    name: "Tauri, React and other libraries",
    license: "MIT, Apache-2.0 and similar",
    url: "https://tauri.app",
    note: "As listed by each package.",
  },
];
