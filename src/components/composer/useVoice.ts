// Dictation with the Web Speech API (T-089). Hidden when the webview has none. The result is
// typed into the draft; nothing is sent until the owner presses Send.
import { useCallback, useEffect, useRef, useState } from "react";

interface RecognitionResult {
  isFinal: boolean;
  0: { transcript: string };
}
interface RecognitionEvent {
  resultIndex: number;
  results: ArrayLike<RecognitionResult>;
}
interface Recognition {
  continuous: boolean;
  interimResults: boolean;
  lang: string;
  onresult: ((e: RecognitionEvent) => void) | null;
  onerror: ((e: { error: string }) => void) | null;
  onend: (() => void) | null;
  start: () => void;
  stop: () => void;
  abort: () => void;
}
type RecognitionCtor = new () => Recognition;

function ctor(): RecognitionCtor | null {
  const w = window as unknown as { SpeechRecognition?: RecognitionCtor; webkitSpeechRecognition?: RecognitionCtor };
  return w.SpeechRecognition ?? w.webkitSpeechRecognition ?? null;
}

export const voiceSupported = () => ctor() !== null;

const ERRORS: Record<string, string> = {
  "not-allowed": "Microphone access is blocked. Allow it in Windows privacy settings and try again.",
  "service-not-allowed": "Voice input isn't available in this window.",
  network: "Voice input needs an online speech service and couldn't reach it.",
  "audio-capture": "No microphone was found.",
};

export function useVoice(onFinal: (text: string) => void, onError: (message: string) => void) {
  const supported = voiceSupported();
  const [listening, setListening] = useState(false);
  const [interim, setInterim] = useState("");
  const recRef = useRef<Recognition | null>(null);
  const finalRef = useRef(onFinal);
  finalRef.current = onFinal;
  const errorRef = useRef(onError);
  errorRef.current = onError;

  const stop = useCallback(() => {
    recRef.current?.stop();
  }, []);

  /** Stops at once and drops what was still being recognised (a chat switch or a send). */
  const cancel = useCallback(() => {
    const rec = recRef.current;
    if (!rec) return;
    rec.onresult = null;
    rec.abort();
  }, []);

  const start = useCallback(() => {
    const Ctor = ctor();
    if (!Ctor || recRef.current) return;
    const rec = new Ctor();
    rec.continuous = true;
    rec.interimResults = true;
    rec.lang = navigator.language || "en-US";
    rec.onresult = (e) => {
      let live = "";
      for (let i = e.resultIndex; i < e.results.length; i++) {
        const r = e.results[i];
        if (r.isFinal) finalRef.current(r[0].transcript.trim());
        else live += r[0].transcript;
      }
      setInterim(live);
    };
    rec.onerror = (e) => {
      if (e.error !== "no-speech" && e.error !== "aborted") {
        errorRef.current(ERRORS[e.error] ?? `Voice input stopped (${e.error}).`);
      }
    };
    rec.onend = () => {
      recRef.current = null;
      setListening(false);
      setInterim("");
    };
    recRef.current = rec;
    try {
      rec.start();
      setListening(true);
    } catch {
      recRef.current = null;
      errorRef.current("Voice input couldn't start.");
    }
  }, []);

  useEffect(() => () => recRef.current?.abort(), []);

  return { supported, listening, interim, toggle: () => (recRef.current ? stop() : start()), stop, cancel };
}
