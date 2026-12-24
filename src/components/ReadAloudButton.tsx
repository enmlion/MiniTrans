import { useEffect, useRef, useState } from 'react';
import { Volume2 } from 'lucide-react';
import { invoke } from '@tauri-apps/api/core';
import { Button } from '@/components/ui/button';
import type { ReadingEngine } from '@/types';

type ReadingSettings = { readingEngine: ReadingEngine; ttsBaseUrl: string; ttsApiKey: string; ttsModel: string; ttsVoice: string };

let activeAudio: HTMLAudioElement | null = null;
let activeToken = 0;

function stopReading() {
  activeToken += 1;
  if (activeAudio) {
    activeAudio.pause();
    activeAudio.currentTime = 0;
    activeAudio = null;
  }
  if ('speechSynthesis' in window) window.speechSynthesis.cancel();
}

function systemSpeak(text: string) {
  if (!("speechSynthesis" in window) || !text.trim()) return;
  const utterance = new SpeechSynthesisUtterance(text.trim());
  const voices = window.speechSynthesis.getVoices();
  const isEnglish = /^[\x00-\x7f\s]*$/u.test(text);
  utterance.lang = isEnglish ? 'en-US' : 'zh-CN';
  const english = isEnglish ? voices.find((voice) => /^en(?:-|$)/iu.test(voice.lang)) : undefined;
  if (english) {
    utterance.voice = english;
    utterance.lang = english.lang;
  }
  window.speechSynthesis.speak(utterance);
}

export default function ReadAloudButton({ text, settings, className, useDraftConfig = false }: { text: string; settings: ReadingSettings; className?: string; useDraftConfig?: boolean }) {
  const [playing, setPlaying] = useState(false);
  const tokenRef = useRef(0);
  useEffect(() => () => {
    if (tokenRef.current === activeToken) stopReading();
  }, []);

  const onClick = async () => {
    if (playing && tokenRef.current === activeToken) {
      stopReading();
      setPlaying(false);
      return;
    }
    stopReading();
    const token = activeToken;
    tokenRef.current = token;
    setPlaying(true);
    const engine = useDraftConfig ? settings.readingEngine : await invoke<ReadingEngine>('get_reading_engine').catch(() => settings.readingEngine);
    if (engine === 'tts-api') {
      try {
        const source = await invoke<string>('synthesize_speech', {
          text: text.trim(),
          ...(useDraftConfig ? {
            model: settings.ttsModel.trim(),
            voice: settings.ttsVoice.trim(),
            baseUrl: settings.ttsBaseUrl.trim(),
            apiKey: settings.ttsApiKey.trim(),
          } : {}),
        });
        if (tokenRef.current !== activeToken || token !== activeToken) return;
        const audio = new Audio(source);
        activeAudio = audio;
        audio.onended = () => { if (activeAudio === audio) activeAudio = null; if (tokenRef.current === token) setPlaying(false); };
        audio.onerror = () => {
          if (activeAudio === audio) activeAudio = null;
          if (tokenRef.current === token) { systemSpeak(text); setPlaying(false); }
        };
        await audio.play();
        return;
      } catch {
        if (tokenRef.current !== activeToken || token !== activeToken) return;
      }
    }
    if (tokenRef.current === activeToken && token === activeToken) {
      systemSpeak(text);
      setPlaying(false);
    }
  };

  return <Button type="button" variant="ghost" size="icon" className={className} title={playing ? '停止朗读' : '朗读'} aria-label={playing ? '停止朗读' : '朗读'} disabled={!text.trim()} onClick={() => void onClick()}><Volume2 size={15} /></Button>;
}
