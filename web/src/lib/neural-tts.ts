import { engineUrl } from "./engine";

/** Settings voice names -> Microsoft Edge neural voices. */
const NEURAL_VOICES: Record<string, string> = {
  gadis: "id-ID-GadisNeural",
  ardi: "id-ID-ArdiNeural",
  ava: "en-US-AvaMultilingualNeural",
};

export function neuralVoice(choice: string): string {
  const trimmed = choice.trim();
  if (trimmed.includes("-")) return trimmed;
  return NEURAL_VOICES[trimmed] ?? NEURAL_VOICES.gadis;
}

/** Fetch neural MP3 audio for one line from the engine. Throws on failure. */
export async function fetchNeuralSpeech(
  text: string,
  voice: string,
  signal?: AbortSignal,
): Promise<Blob> {
  const response = await fetch(engineUrl("/api/voice/tts"), {
    method: "POST",
    headers: { "content-type": "application/json" },
    body: JSON.stringify({ text, voice: neuralVoice(voice) }),
    signal,
  });
  if (!response.ok) {
    const detail = await response.text().catch(() => "");
    let message = detail.trim();
    try {
      const parsed = JSON.parse(message) as { error?: string };
      if (parsed?.error) message = parsed.error;
    } catch {
      /* plain text body */
    }
    throw new Error(message.slice(0, 200) || `Neural voice failed (${response.status})`);
  }
  const blob = await response.blob();
  if (!blob.size) throw new Error("Neural voice returned no audio");
  return blob;
}
