import { useEffect, useRef, useState } from 'react';
import { Volume2 } from 'lucide-react';
import { invoke } from '@tauri-apps/api/core';
import { Button } from '@/components/ui/button';
import type { PronunciationAccent, PronunciationRate, ReadingEngine } from '@/types';

type ReadingSettings = { readingEngine: ReadingEngine; ttsBaseUrl: string; ttsApiKey: string; ttsModel: string; ttsVoiceUs: string; ttsVoiceUk: string; ttsAccent: PronunciationAccent; ttsRate: PronunciationRate; ttsAutoPronounce: boolean; ttsHoverPronounce: boolean };

let activeAudio: HTMLAudioElement | null = null;
let activeObjectUrl: string | null = null;
let activeToken = 0;

function stopReading() {
  activeToken += 1;
  if (activeAudio) {
    activeAudio.pause();
    activeAudio.currentTime = 0;
    activeAudio = null;
  }
  if (activeObjectUrl) {
    URL.revokeObjectURL(activeObjectUrl);
    activeObjectUrl = null;
  }
  if ('speechSynthesis' in window) window.speechSynthesis.cancel();
}

function waitForVoices(): Promise<SpeechSynthesisVoice[]> {
  if (!('speechSynthesis' in window)) return Promise.reject(new Error('当前 WebView 不支持系统语音。'));
  const synth = window.speechSynthesis;
  const available = synth.getVoices();
  if (available.length) return Promise.resolve(available);
  return new Promise((resolve) => {
    let settled = false;
    const finish = () => {
      if (settled) return;
      settled = true;
      window.clearTimeout(timer);
      synth.removeEventListener('voiceschanged', handleVoicesChanged);
      resolve(synth.getVoices());
    };
    const handleVoicesChanged = () => {
      if (synth.getVoices().length) finish();
    };
    const timer = window.setTimeout(finish, 1500);
    synth.addEventListener('voiceschanged', handleVoicesChanged);
  });
}

async function systemSpeak(text: string, rate: PronunciationRate, accent: PronunciationAccent, stillCurrent: () => boolean): Promise<void> {
  if (!('speechSynthesis' in window)) throw new Error('当前 WebView 不支持系统语音。');
  const synth = window.speechSynthesis;
  synth.cancel();
  const voices = await waitForVoices();
  if (!voices.length) throw new Error('系统未检测到可用语音。');
  const voiceDetails = voices.map(({ name, lang, localService, default: isDefault }) => ({ name, lang, localService, default: isDefault }));
  console.info('[MiniTrans TTS] speechSynthesis voices:', voiceDetails);
  if (!stillCurrent()) return;

  const utterance = new SpeechSynthesisUtterance(text.trim());
  const isEnglish = /^[\x00-\x7f\s]*$/u.test(text);
  const localePrefix = isEnglish ? accent === 'uk' ? 'en-gb' : 'en-us' : 'zh';
  const matchingLanguage = (voice: SpeechSynthesisVoice) => voice.lang.toLowerCase().startsWith(localePrefix);
  const fallbackLanguage = (voice: SpeechSynthesisVoice) => isEnglish ? /^en(?:-|$)/iu.test(voice.lang) : /^zh(?:-|$)/iu.test(voice.lang);
  const localVoices = voices.filter((voice) => voice.localService);
  const matchingVoice = localVoices.find(matchingLanguage) ?? voices.find(matchingLanguage) ?? localVoices.find(fallbackLanguage) ?? voices.find(fallbackLanguage);
  const voice = matchingVoice ?? localVoices.find((item) => item.default) ?? localVoices[0] ?? voices.find((item) => item.default) ?? voices[0];
  console.info('[MiniTrans TTS] Selected speech voice:', { name: voice.name, lang: voice.lang, localService: voice.localService, default: voice.default });
  utterance.voice = voice;
  utterance.lang = voice.lang || (isEnglish ? 'en-US' : 'zh-CN');
  utterance.rate = rate;

  await new Promise<void>((resolve, reject) => {
    const startTimer = window.setTimeout(() => reject(new Error('系统语音未能启动，请检查 Windows 语音服务。')), 5000);
    utterance.onstart = () => window.clearTimeout(startTimer);
    utterance.onend = () => { window.clearTimeout(startTimer); resolve(); };
    utterance.onerror = (event) => {
      window.clearTimeout(startTimer);
      const failure = event.error || '未知错误';
      if (failure === 'synthesis-failed') {
        reject(new Error('系统语音合成失败（synthesis-failed）。请检查 Windows 设置中的语音语言包和 Microsoft 离线语音，或切换到 TTS API。'));
      } else {
        reject(new Error(`系统语音播放失败：${failure}`));
      }
    };
    window.setTimeout(() => {
      if (stillCurrent()) synth.speak(utterance);
      else { window.clearTimeout(startTimer); resolve(); }
    }, 50);
  });
}

function playAudio(bytes: number[], mimeType: string): Promise<void> {
  return new Promise((resolve, reject) => {
    const blob = new Blob([Uint8Array.from(bytes)], { type: mimeType });
    const objectUrl = URL.createObjectURL(blob);
    const audio = new Audio(objectUrl);
    activeAudio = audio;
    activeObjectUrl = objectUrl;
    const finish = (error?: Error) => {
      if (activeAudio === audio) activeAudio = null;
      if (activeObjectUrl === objectUrl) activeObjectUrl = null;
      URL.revokeObjectURL(objectUrl);
      if (error) reject(error);
      else resolve();
    };
    audio.onended = () => {
      finish();
    };
    audio.onerror = () => {
      finish(new Error(`TTS 音频播放失败${audio.error?.message ? `：${audio.error.message}` : '。'}`));
    };
    void audio.play().catch((error: unknown) => {
      finish(error instanceof Error ? error : new Error(String(error)));
    });
  });
}

export default function ReadAloudButton({ text, settings, className, useDraftConfig = false, buttonLabel, onErrorChange, showInlineError = true, autoPlayToken, onAutoPlay }: { text: string; settings: ReadingSettings; className?: string; useDraftConfig?: boolean; buttonLabel?: string; onErrorChange?: (message: string) => void; showInlineError?: boolean; autoPlayToken?: number; onAutoPlay?: (token: number) => void }) {
  const [playing, setPlaying] = useState(false);
  const [errorMessage, setErrorMessage] = useState('');
  const tokenRef = useRef(0);
  const hoverTimerRef = useRef<number | null>(null);
  const hoverPlayedRef = useRef(false);
  const autoStartedTokenRef = useRef<number | null>(null);
  const updateError = (message: string) => {
    setErrorMessage(message);
    onErrorChange?.(message);
  };
  useEffect(() => () => {
    if (hoverTimerRef.current !== null) window.clearTimeout(hoverTimerRef.current);
    if (tokenRef.current === activeToken) stopReading();
  }, []);
  useEffect(() => {
    updateError('');
  }, [settings.readingEngine, settings.ttsBaseUrl, settings.ttsApiKey, settings.ttsModel, settings.ttsVoiceUs, settings.ttsVoiceUk, settings.ttsAccent, settings.ttsRate]);

  const onClick = async () => {
    if (playing && tokenRef.current === activeToken) {
      stopReading();
      setPlaying(false);
      updateError('');
      return;
    }
    stopReading();
    const token = activeToken;
    tokenRef.current = token;
    setPlaying(true);
    updateError('');

    let engine = settings.readingEngine;
    if (!useDraftConfig) {
      try {
        engine = await invoke<ReadingEngine>('get_reading_engine');
      } catch (error) {
        console.error('[MiniTrans TTS] Failed to read the active engine setting.', error);
        updateError(`读取朗读设置失败：${String(error)}`);
      }
    }
    if (tokenRef.current !== activeToken || token !== activeToken) return;

    if (engine === 'tts-api') {
      try {
        const selectedVoice = settings.ttsAccent === 'uk'
          ? settings.ttsVoiceUk.trim() || settings.ttsVoiceUs.trim()
          : settings.ttsVoiceUs.trim();
        const source = await invoke<{ bytes: number[]; mimeType: string }>('synthesize_speech', {
          text: text.trim(),
          ...(useDraftConfig ? {
            model: settings.ttsModel.trim(),
            voice: selectedVoice,
            rate: settings.ttsRate,
            baseUrl: settings.ttsBaseUrl.trim(),
            ...(settings.ttsApiKey.trim() ? { apiKey: settings.ttsApiKey.trim() } : {}),
          } : {}),
        });
        if (tokenRef.current !== activeToken || token !== activeToken) return;
        await playAudio(source.bytes, source.mimeType);
        if (tokenRef.current === token && token === activeToken) setPlaying(false);
        return;
      } catch (error) {
        if (tokenRef.current !== activeToken || token !== activeToken) return;
        const message = error instanceof Error ? error.message : String(error);
        console.error('[MiniTrans TTS] API synthesis or playback failed.', error);
        updateError(`TTS API 朗读失败：${message}`);
        setPlaying(false);
        return;
      }
    }

    try {
      await systemSpeak(text, settings.ttsRate, settings.ttsAccent, () => tokenRef.current === token && token === activeToken);
      if (tokenRef.current !== activeToken || token !== activeToken) return;
    } catch (error) {
      if (tokenRef.current !== activeToken || token !== activeToken) return;
      console.error('[MiniTrans TTS] System speech failed.', error);
      updateError(error instanceof Error ? error.message : String(error));
    } finally {
      if (tokenRef.current === token && token === activeToken) setPlaying(false);
    }
  };

  useEffect(() => {
    if (!settings.ttsAutoPronounce || autoPlayToken === undefined || autoPlayToken <= 0 || !text.trim() || autoStartedTokenRef.current === autoPlayToken) return;
    autoStartedTokenRef.current = autoPlayToken;
    onAutoPlay?.(autoPlayToken);
    void onClick();
  }, [autoPlayToken, text, settings.ttsAutoPronounce]);

  const handleMouseEnter = () => {
    if (!settings.ttsHoverPronounce || playing || hoverPlayedRef.current || hoverTimerRef.current !== null) return;
    hoverTimerRef.current = window.setTimeout(() => {
      hoverTimerRef.current = null;
      if (!playing) {
        hoverPlayedRef.current = true;
        void onClick();
      }
    }, 200);
  };
  const handleMouseLeave = () => {
    if (hoverTimerRef.current !== null) window.clearTimeout(hoverTimerRef.current);
    hoverTimerRef.current = null;
    hoverPlayedRef.current = false;
  };

  return <span className="read-aloud-control">
    <Button type="button" variant={buttonLabel ? 'secondary' : 'ghost'} size={buttonLabel ? 'sm' : 'icon'} className={`${className ?? ''}${playing ? ' is-playing' : ''}`} title={playing ? '停止朗读' : buttonLabel ? '试听朗读' : '朗读'} aria-label={playing ? '停止朗读' : buttonLabel ? '试听朗读' : '朗读'} disabled={!text.trim()} onClick={() => void onClick()} onMouseEnter={handleMouseEnter} onMouseLeave={handleMouseLeave}><Volume2 size={15} />{buttonLabel && <span>{playing ? '正在试听' : buttonLabel}</span>}</Button>
    {showInlineError && errorMessage && <small className="read-aloud-error" role="status">{errorMessage}</small>}
  </span>;
}
