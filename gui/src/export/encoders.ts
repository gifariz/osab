// The animation export's encoders: frames (canvases) in, a file's bytes out. Video by the webview's own encoder
// (WebCodecs): VP9 or VP8 in WebM, H.264 in MP4 where the computer has an H.264 encoder, each frame stamped with its
// own time, so the file's timing never depends on how fast the frames were drawn. GIF by a small bundled encoder,
// a palette per frame, with optional dithering. Bundled: mp4-muxer and webm-muxer (MIT), gifenc (MIT).

import { GIFEncoder, applyPalette, quantize } from "gifenc";
import { ArrayBufferTarget as Mp4Target, Muxer as Mp4Muxer } from "mp4-muxer";
import { ArrayBufferTarget as WebmTarget, Muxer as WebmMuxer } from "webm-muxer";

/** Takes the frames in order and gives the file. */
export interface FrameWriter {
  add(frame: HTMLCanvasElement): Promise<void>;
  finish(): Promise<Uint8Array>;
  /** Drops the work (cancelled). */
  close(): void;
}

/** The codecs tried for each video format, best first. */
const CODECS = {
  // H.264 High, Main, then Baseline, at levels for 4K down to 1080p.
  mp4: ["avc1.640034", "avc1.4d0034", "avc1.420034", "avc1.640028", "avc1.4d0028", "avc1.42001f"],
  webm: ["vp09.00.40.08", "vp09.00.10.08", "vp8"],
} as const;

/** The encoder settings for a video format at this size, rate and bit rate; null when the computer has no encoder for it. */
export async function videoConfig(format: "webm" | "mp4", width: number, height: number, fps: number, bitrate: number): Promise<VideoEncoderConfig | null> {
  if (typeof VideoEncoder === "undefined") return null;
  for (const codec of CODECS[format]) {
    const config: VideoEncoderConfig = { codec, width, height, framerate: fps, bitrate, ...(format === "mp4" ? { avc: { format: "avc" } } : {}) };
    try {
      const r = await VideoEncoder.isConfigSupported(config);
      if (r.supported) return { ...config, ...r.config };
    } catch {
      // Not this codec: the next one.
    }
  }
  return null;
}

/** A video file of frames `1/fps` apart (a key frame every two seconds). */
export function videoWriter(format: "webm" | "mp4", config: VideoEncoderConfig, fps: number): FrameWriter {
  const { width, height } = config as { width: number; height: number };
  const mp4 = format === "mp4" ? new Mp4Muxer({ target: new Mp4Target(), video: { codec: "avc", width, height, frameRate: fps }, fastStart: "in-memory" }) : null;
  const webm =
    format === "webm" ? new WebmMuxer({ target: new WebmTarget(), video: { codec: config.codec.startsWith("vp8") ? "V_VP8" : "V_VP9", width, height, frameRate: fps } }) : null;
  let failed: unknown = null;
  const encoder = new VideoEncoder({
    output: (chunk, meta) => (mp4 ? mp4.addVideoChunk(chunk, meta) : webm!.addVideoChunk(chunk, meta)),
    error: (e) => (failed = e),
  });
  encoder.configure(config);
  let n = 0;
  const step = Math.round(1e6 / fps);
  return {
    async add(canvas) {
      if (failed) throw failed;
      const frame = new VideoFrame(canvas, { timestamp: Math.round((n * 1e6) / fps), duration: step });
      encoder.encode(frame, { keyFrame: n % Math.max(1, Math.round(2 * fps)) === 0 });
      frame.close();
      n++;
      // Not too many frames waiting in the encoder (each holds a picture).
      while (encoder.encodeQueueSize > 3 && !failed) await new Promise((r) => setTimeout(r, 1));
    },
    async finish() {
      await encoder.flush();
      if (failed) throw failed;
      encoder.close();
      if (mp4) {
        mp4.finalize();
        return new Uint8Array(mp4.target.buffer);
      }
      webm!.finalize();
      return new Uint8Array(webm!.target.buffer);
    },
    close() {
      if (encoder.state !== "closed") encoder.close();
    },
  };
}

/**
 * A GIF of frames `1/fps` apart: each frame its own palette of `colors`, dithered (Floyd-Steinberg) or not;
 * `times`: how many times it plays (0: forever).
 */
export function gifWriter(width: number, height: number, fps: number, colors: number, dither: boolean, times: number): FrameWriter {
  const gif = GIFEncoder();
  const delay = Math.max(20, Math.round(1000 / fps / 10) * 10);
  // The format's loop count is the plays after the first; once: none written.
  const repeat = times === 0 ? 0 : times === 1 ? -1 : times - 1;
  let first = true;
  return {
    async add(canvas) {
      const data = canvas.getContext("2d")!.getImageData(0, 0, width, height).data;
      const palette = quantize(data, colors, { format: "rgb444" });
      const index = dither ? ditherTo(data, width, height, palette) : applyPalette(data, palette, "rgb444");
      gif.writeFrame(index, width, height, { palette, delay, ...(first ? { repeat } : {}) });
      first = false;
      // Let the window draw its progress.
      await new Promise((r) => setTimeout(r, 0));
    },
    async finish() {
      gif.finish();
      return gif.bytes();
    },
    close() {},
  };
}

/** The frame's pixels as palette numbers, each pixel's error spread to its neighbours (Floyd-Steinberg). */
export function ditherTo(rgba: Uint8ClampedArray | Uint8Array, width: number, height: number, palette: number[][]): Uint8Array {
  const out = new Uint8Array(width * height);
  const err = new Float32Array(width * height * 3);
  // Nearest colour by a 5-bit key (32,768 kept answers).
  const near = new Int16Array(32768).fill(-1);
  const nearest = (r: number, g: number, b: number) => {
    const key = ((r >> 3) << 10) | ((g >> 3) << 5) | (b >> 3);
    let k = near[key];
    if (k >= 0) return k;
    let best = Infinity;
    for (let i = 0; i < palette.length; i++) {
      const p = palette[i];
      const d = (p[0] - r) ** 2 + (p[1] - g) ** 2 + (p[2] - b) ** 2;
      if (d < best) [best, k] = [d, i];
    }
    near[key] = k;
    return k;
  };
  const clamp = (v: number) => (v < 0 ? 0 : v > 255 ? 255 : v);
  for (let y = 0; y < height; y++) {
    for (let x = 0; x < width; x++) {
      const i = y * width + x;
      const c = [clamp(rgba[4 * i] + err[3 * i]), clamp(rgba[4 * i + 1] + err[3 * i + 1]), clamp(rgba[4 * i + 2] + err[3 * i + 2])];
      const k = nearest(c[0] | 0, c[1] | 0, c[2] | 0);
      out[i] = k;
      const p = palette[k];
      for (let ch = 0; ch < 3; ch++) {
        const e = c[ch] - p[ch];
        if (x + 1 < width) err[3 * (i + 1) + ch] += (e * 7) / 16;
        if (y + 1 < height) {
          if (x > 0) err[3 * (i + width - 1) + ch] += (e * 3) / 16;
          err[3 * (i + width) + ch] += (e * 5) / 16;
          if (x + 1 < width) err[3 * (i + width + 1) + ch] += e / 16;
        }
      }
    }
  }
  return out;
}

/** A file's first bytes say what it is: WebM (EBML), MP4 (`ftyp`) or GIF (`GIF89a`). */
export function fileKind(b: Uint8Array): "webm" | "mp4" | "gif" | null {
  if (b[0] === 0x1a && b[1] === 0x45 && b[2] === 0xdf && b[3] === 0xa3) return "webm";
  if (String.fromCharCode(...b.slice(4, 8)) === "ftyp") return "mp4";
  if (String.fromCharCode(...b.slice(0, 6)) === "GIF89a") return "gif";
  return null;
}
