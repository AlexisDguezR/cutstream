// Third-party software and content, for Settings → About, in English and
// Spanish. The same list is in src-tauri/licenses/THIRD-PARTY-NOTICES.txt
// (English only), shipped with the app: keep both in step.

/** Text that reads differently per UI language; names and license ids don't. */
export type Text = string | { en: string; es: string };

/** `text` in the UI's language. */
export function local(text: Text, lang: "en" | "es"): string {
  return typeof text === "string" ? text : text[lang];
}

export interface Notice {
  name: Text;
  license: Text;
  /** Where it's from, or its license. */
  url: string;
  note?: Text;
  /** Words of `note` shown as a link (the same words in each language). */
  noteLink?: { text: Text; url: string };
  /** Source code, for GPL software. */
  source?: string;
}

export const SHIPPED: Notice[] = [
  {
    name: "FFmpeg 9.1",
    license: "GPL-3.0-or-later",
    url: "https://ffmpeg.org",
    note: {
      en: "Cuts, lays out and encodes clips and draws the captions. Built by Martin Riedl (macOS) and BtbN (Windows).",
      es: "Corta, acomoda y codifica los clips y dibuja los subtítulos. Compilado por Martin Riedl (macOS) y BtbN (Windows).",
    },
    source: "https://ffmpeg.org/download.html",
  },
  {
    name: "yt-dlp",
    license: "The Unlicense",
    url: "https://github.com/yt-dlp/yt-dlp",
    note: {
      en: "Downloads streams and lists channels. Includes Python and other libraries, each under its own license. Newer releases may be downloaded from its GitHub page.",
      es: "Descarga streams y lista canales. Incluye Python y otras bibliotecas, cada una con su propia licencia. Las versiones nuevas pueden descargarse de su página de GitHub.",
    },
    noteLink: { text: { en: "GitHub page", es: "página de GitHub" }, url: "https://github.com/yt-dlp/yt-dlp/releases" },
  },
  { name: "whisper.cpp", license: "MIT", url: "https://github.com/ggml-org/whisper.cpp", note: { en: "Transcribes speech.", es: "Transcribe la voz." } },
  {
    name: "llama.cpp",
    license: "MIT",
    url: "https://github.com/ggml-org/llama.cpp",
    note: {
      en: "Runs the local AI. On Windows it's the Vulkan build, which uses the GPU through the Vulkan driver already installed (no Vulkan files are included), with the LLVM OpenMP runtime (Apache-2.0 with LLVM exceptions).",
      es: "Ejecuta la IA local. En Windows es la versión Vulkan, que usa la GPU a través del controlador Vulkan ya instalado (no incluye archivos de Vulkan), con el runtime OpenMP de LLVM (Apache-2.0 con excepciones de LLVM).",
    },
  },
  {
    name: "Microsoft Visual C++ Redistributable",
    license: { en: "Microsoft license terms", es: "Términos de licencia de Microsoft" },
    url: "https://learn.microsoft.com/cpp/windows/latest-supported-vc-redist",
    note: { en: "Windows only, installed if missing.", es: "Solo en Windows; se instala si falta." },
  },
];

export const DOWNLOADED: Notice[] = [
  {
    name: { en: "Whisper speech models (OpenAI)", es: "Modelos de voz Whisper (OpenAI)" },
    license: "MIT",
    url: "https://huggingface.co/ggerganov/whisper.cpp",
  },
  {
    name: { en: "whisper.cpp CUDA build", es: "whisper.cpp, versión CUDA" },
    license: "MIT; NVIDIA CUDA Toolkit EULA",
    url: "https://github.com/ggml-org/whisper.cpp/releases",
    note: {
      en: "Windows with an NVIDIA GPU only: transcribes on the GPU. Includes NVIDIA's CUDA runtime libraries (CUDA Runtime, cuBLAS, NVRTC) under the CUDA EULA. NVIDIA and CUDA are trademarks of NVIDIA Corporation.",
      es: "Solo en Windows con una GPU NVIDIA: transcribe en la GPU. Incluye las bibliotecas de runtime CUDA de NVIDIA (CUDA Runtime, cuBLAS, NVRTC) bajo la CUDA EULA. NVIDIA y CUDA son marcas registradas de NVIDIA Corporation.",
    },
    noteLink: { text: "CUDA EULA", url: "https://docs.nvidia.com/cuda/eula/index.html" },
  },
  { name: "Silero VAD", license: "MIT", url: "https://github.com/snakers4/silero-vad" },
  {
    name: { en: "Qwen3 Instruct 2507 models (Alibaba Qwen)", es: "Modelos Qwen3 Instruct 2507 (Alibaba Qwen)" },
    license: "Apache-2.0",
    url: "https://huggingface.co/Qwen",
    note: { en: "The local AI; GGUF files by Unsloth.", es: "La IA local; archivos GGUF de Unsloth." },
  },
  {
    name: { en: "NanoTrack v3 object tracker (SiamTrackers)", es: "Rastreador de objetos NanoTrack v3 (SiamTrackers)" },
    license: "Apache-2.0",
    url: "https://github.com/HonglinChu/SiamTrackers/tree/master/NanoTrack",
    note: {
      en: "Optional AI subject tracking in the layout editor; run by tract (MIT/Apache-2.0).",
      es: "Seguimiento opcional de sujetos con IA en el editor de diseño; lo ejecuta tract (MIT/Apache-2.0).",
    },
  },
  {
    name: "Google Fonts",
    license: { en: "OFL-1.1, Apache-2.0 or UFL", es: "OFL-1.1, Apache-2.0 o UFL" },
    url: "https://fonts.google.com",
    note: {
      en: "Each font's license is on its page. Downloaded only when picked; Noto Emoji (OFL-1.1) when a clip has emoji.",
      es: "La licencia de cada fuente está en su página. Solo se descarga al elegirla; Noto Emoji (OFL-1.1), cuando un clip tiene emoji.",
    },
  },
];

export const BUILT_IN: Notice[] = [
  {
    name: { en: "YuNet face detector (OpenCV Zoo)", es: "Detector de caras YuNet (OpenCV Zoo)" },
    license: "MIT",
    url: "https://github.com/opencv/opencv_zoo/tree/main/models/face_detection_yunet",
    note: {
      en: "Finds the facecam in the layout editor; run by tract (MIT/Apache-2.0).",
      es: "Encuentra la facecam en el editor de diseño; lo ejecuta tract (MIT/Apache-2.0).",
    },
  },
  {
    name: "Simple Icons",
    license: "CC0-1.0",
    url: "https://simpleicons.org",
    note: {
      en: "Platform logos; they are trademarks of their owners, used only to name the platforms.",
      es: "Logos de las plataformas; son marcas registradas de sus dueños, usadas solo para nombrar las plataformas.",
    },
  },
  {
    name: { en: "Tauri, React and other libraries", es: "Tauri, React y otras bibliotecas" },
    license: { en: "MIT, Apache-2.0 and similar", es: "MIT, Apache-2.0 y similares" },
    url: "https://tauri.app",
    note: { en: "As listed by each package.", es: "Según lo indica cada paquete." },
  },
];
