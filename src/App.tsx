import { useEffect, useLayoutEffect, useRef, useState } from 'react';
import { listen } from '@tauri-apps/api/event';
import { currentMonitor, getCurrentWindow } from '@tauri-apps/api/window';
import { invoke } from '@tauri-apps/api/core';
import { Check, Copy, Languages, LoaderCircle, Pin, PinOff, RotateCw } from 'lucide-react';
import SettingsView from './views/SettingsView';
import ToolbarView from './views/ToolbarView';
import TranslationLoading from './components/TranslationLoading';
import AnimatedMarkdown from './components/AnimatedMarkdown';
import ReadAloudButton from './components/ReadAloudButton';
import { Button } from './components/ui/button';
import { Card, CardContent, CardHeader } from './components/ui/card';
import { Separator } from './components/ui/separator';
import { DEFAULT_CONFIG, LANGUAGE_OPTIONS, splitLegacyEndpoint, WINDOW_LABELS, type ApiMode, type ApiProfile, type DictionaryAiMode, type LoadingStyle, type MotionLevel, type PronunciationAccent, type PronunciationRate, type ReadingEngine, type ReadingFontFamily, type TextRevealStyle, type TranslationConfig, type ViewName } from './types';

type NativeConfig = { apiUrl?: string; apiMode: ApiMode; apiHost: string; apiPath: string; apiKey?: string; apiKeyConfigured?: boolean; apiKeyChanged?: boolean; youdaoAppKey: string; youdaoSecret: string; model: string; targetLanguage: string; enabled: boolean; apiProfiles: Partial<Record<ApiMode, ApiProfile>>; systemPrompt?: string; motionLevel?: MotionLevel; loadingStyle?: LoadingStyle; textRevealStyle?: TextRevealStyle; fontFamily?: ReadingFontFamily; fontSize?: 14 | 15 | 16 | 18 | 20; dictionaryAiMode?: DictionaryAiMode; customCacheDir?: string | null; readingEngine?: ReadingEngine; ttsBaseUrl?: string; ttsApiKey?: string; ttsApiKeyConfigured?: boolean; ttsApiKeyChanged?: boolean; ttsModel?: string; ttsVoice?: string; ttsVoiceUs?: string; ttsVoiceUk?: string; ttsAccent?: PronunciationAccent; ttsRate?: PronunciationRate; ttsAutoPronounce?: boolean; ttsHoverPronounce?: boolean };
type CacheStorageInfo = { root: string; dictionaryDir: string; ttsDir: string; source: 'custom' | 'portable' | 'system-fallback' };
type TranslationResponse = { text: string; cached: boolean };

const READING_FONT_STACKS: Record<ReadingFontFamily, string> = {
  harmony: '"HarmonyOS Sans SC", "HarmonyOS Sans", "Microsoft YaHei UI", sans-serif',
  system: 'system-ui, -apple-system, "Microsoft YaHei UI", sans-serif',
  yahei: '"Microsoft YaHei UI", "Microsoft YaHei", sans-serif',
  pingfang: '"PingFang SC", "Noto Sans SC", "Microsoft YaHei UI", sans-serif',
  serif: 'Georgia, "Noto Serif SC", "SimSun", serif',
  mono: '"Cascadia Code", Consolas, "Microsoft YaHei UI", monospace',
};

const FIXED_TRANSLATION_PHRASES = new Set(['a lot of', 'as well as', 'according to', 'because of', 'by the way', 'in front of', 'look forward to', 'once upon a time', 'out of date', 'take care of', 'the day before']);

function detectSelectionTargetLanguage(text: string) {
  const source = text.trim();
  const hanCount = [...source.matchAll(/[\u3400-\u4dbf\u4e00-\u9fff\uf900-\ufaff]/gu)].length;
  if (!hanCount) return '中文（简体）';
  // Kana and Hangul indicate another East Asian source language, so translate those to Chinese.
  if (/[\u3040-\u30ff\uac00-\ud7af]/u.test(source)) return '中文（简体）';
  const letters = [...source.matchAll(/\p{L}/gu)].length;
  return hanCount / Math.max(letters, 1) >= 0.3 ? '英语' : '中文（简体）';
}

function isSentenceSelection(text: string) {
  const source = text.trim();
  const hanCount = [...source.matchAll(/[\u3400-\u4dbf\u4e00-\u9fff\uf900-\ufaff]/gu)].length;
  if (hanCount >= 8 || (hanCount >= 4 && /[，。！？；：、]/u.test(source))) return true;
  const normalized = source.toLowerCase().replace(/\s+/gu, ' ');
  const lexicalTokens = source.match(/[\p{L}\p{N}]+/gu) ?? [];
  if (lexicalTokens.length >= 2 && /[.!?。！？；]/u.test(source)) return true;
  const words = normalized.match(/[a-z]+(?:['’-][a-z]+)*/gu) ?? [];
  return words.length >= 3 && !FIXED_TRANSLATION_PHRASES.has(normalized);
}

function applyReadingTypography(family: ReadingFontFamily, size: number) {
  const root = document.documentElement;
  root.style.setProperty('--dict-font-family', READING_FONT_STACKS[family]);
  root.style.setProperty('--dict-font-size', `${size}px`);
}

function App() {
  const label = getCurrentWindow().label;
  const view: ViewName = label === WINDOW_LABELS.settings ? 'settings' : label === WINDOW_LABELS.toolbar ? 'toolbar' : 'translator';
  document.documentElement.dataset.view = view;
  const [activeMotion, setActiveMotion] = useState<MotionLevel>('medium');
  const [activeTextRevealStyle, setActiveTextRevealStyle] = useState<TextRevealStyle>('blur');
  useEffect(() => {
    const textInputTypes = new Set(['text', 'search', 'email', 'password', 'tel', 'url', 'number']);
    const handleContextMenu = (event: MouseEvent) => {
      const target = event.target;
      if (target instanceof Element) {
        const control = target.closest('input, textarea, [contenteditable]');
        if (control instanceof HTMLInputElement) {
          if (textInputTypes.has(control.type) && !control.matches(':disabled')) return;
        } else if (control instanceof HTMLTextAreaElement) {
          if (!control.matches(':disabled')) return;
        } else if (control instanceof HTMLElement && control.isContentEditable &&
            !control.hasAttribute('disabled') && control.getAttribute('aria-disabled') !== 'true') {
          return;
        }
      }
      event.preventDefault();
    };
    document.addEventListener('contextmenu', handleContextMenu);
    return () => document.removeEventListener('contextmenu', handleContextMenu);
  }, []);

  useEffect(() => {
    let disposed = false;
    const apply = (level: MotionLevel) => { document.documentElement.dataset.motion = level; setActiveMotion(level); };
    const unlisten = listen<MotionLevel>('minitrans://motion-level', ({ payload }) => {
      if (payload === 'off' || payload === 'low' || payload === 'medium' || payload === 'high') apply(payload);
    });
    const unlistenLoading = listen<LoadingStyle>('minitrans://loading-style', ({ payload }) => {
      if (payload === 'decode' || payload === 'glide' || payload === 'shimmer' || payload === 'dots') document.documentElement.dataset.loadingStyle = payload;
    });
    const unlistenTextReveal = listen<TextRevealStyle>('minitrans://text-reveal-style', ({ payload }) => {
      if (payload === 'blur' || payload === 'scramble' || payload === 'wipe' || payload === 'slide' || payload === 'pop') {
        document.documentElement.dataset.textRevealStyle = payload;
        setActiveTextRevealStyle(payload);
      }
    });
    const unlistenTypography = listen<{ family: ReadingFontFamily; size: 14 | 15 | 16 | 18 | 20 }>('minitrans://reading-typography', ({ payload }) => {
      if (payload && payload.family in READING_FONT_STACKS && [14, 15, 16, 18, 20].includes(payload.size)) {
        applyReadingTypography(payload.family, payload.size);
      }
    });
    void invoke<NativeConfig>('get_config').then((value) => {
      if (!disposed) {
        apply(value.motionLevel ?? 'medium');
        document.documentElement.dataset.loadingStyle = value.loadingStyle ?? 'decode';
        document.documentElement.dataset.textRevealStyle = value.textRevealStyle ?? 'blur';
        setActiveTextRevealStyle(value.textRevealStyle ?? 'blur');
        const family = value.fontFamily ?? 'harmony';
        const size = value.fontSize ?? 16;
        applyReadingTypography(family, size);
      }
    }).catch(() => { if (!disposed) apply('medium'); });
    return () => { disposed = true; void unlisten.then((off) => off()); void unlistenLoading.then((off) => off()); void unlistenTextReveal.then((off) => off()); void unlistenTypography.then((off) => off()); };
  }, []);
  const [config, setConfig] = useState(DEFAULT_CONFIG);
  const [savedConfig, setSavedConfig] = useState(DEFAULT_CONFIG);
  const [configReady, setConfigReady] = useState(false);
  const [draft, setDraft] = useState('');
  const [translation, setTranslation] = useState('');
  const [translationCached, setTranslationCached] = useState<boolean | null>(null);
  const [busy, setBusy] = useState(false);
  const [copied, setCopied] = useState(false);
  const [saved, setSaved] = useState(false);
  const [notice, setNotice] = useState('');
  const [models, setModels] = useState<string[]>([]);
  const [fetchingModels, setFetchingModels] = useState(false);
  const [pinned, setPinned] = useState(false);
  const selectedTargetLanguage = useRef(DEFAULT_CONFIG.targetLanguage);
  const manualTargetLanguage = useRef(false);
  const streamedText = useRef('');
  const streamFlushTimer = useRef<number | null>(null);
  const requestId = useRef(0);
  const resultRef = useRef<HTMLDivElement>(null);
  const resultScrollRef = useRef<HTMLElement>(null);
  const lastHeight = useRef(0);
  const maxWindowHeight = useRef(520);
  const resizeTimer = useRef<number | null>(null);
  const latestHeight = useRef(240);

  useEffect(() => {
    const syncWindowVisibility = () => {
      document.documentElement.dataset.windowHidden = document.visibilityState === 'hidden' ? 'true' : 'false';
    };
    syncWindowVisibility();
    document.addEventListener('visibilitychange', syncWindowVisibility);
    return () => {
      document.removeEventListener('visibilitychange', syncWindowVisibility);
      delete document.documentElement.dataset.windowHidden;
    };
  }, []);

  useLayoutEffect(() => {
    if (view !== 'translator' || !resultRef.current) return;
    const element = resultRef.current;
    const card = element.closest<HTMLElement>('.lookup-card');
    const scrollElement = resultScrollRef.current;
    if (!card || !scrollElement) return;
    const sourceElement = card.querySelector<HTMLElement>('.lookup-source');
    let disposed = false;
    let unlistenMoved: (() => void) | undefined;
    let unlistenScale: (() => void) | undefined;
    const getChromeHeight = () => {
      const selectors = ['.lookup-header', '.lookup-language-bar', '.lookup-footer', ':scope > [role="separator"]'];
      const chrome = selectors.reduce((total, selector) => {
        const node = card.querySelector<HTMLElement>(selector);
        return total + (node ? node.offsetHeight : 0);
      }, 2);
      const sourceHeight = sourceElement ? Math.min(sourceElement.offsetHeight, 60) : 0;
      return Math.ceil(chrome + sourceHeight);
    };
    const resize = () => {
      const maxHeight = maxWindowHeight.current;
      const chromeHeight = getChromeHeight();
      const maxResultHeight = Math.max(0, maxHeight - chromeHeight);
      card.style.setProperty('--translation-result-max-height', `${maxResultHeight}px`);
      scrollElement.dataset.overflow = element.scrollHeight > maxResultHeight + 1 ? 'true' : 'false';
      const actualHeight = card.offsetHeight;
      const minimumHeight = Math.min(140, maxHeight);
      latestHeight.current = Math.min(maxHeight, Math.max(minimumHeight, actualHeight));
      const nextHeight = latestHeight.current;
      if (lastHeight.current > 0 && Math.abs(nextHeight - lastHeight.current) < 2) return;
      if (resizeTimer.current !== null) return;
      resizeTimer.current = window.setTimeout(() => {
        resizeTimer.current = null;
        const target = latestHeight.current;
        if (target === lastHeight.current) return;
        lastHeight.current = target;
        void invoke('resize_translation_window', { height: target }).catch(() => {});
      }, 80);
    };
    const updateMonitorBounds = async () => {
      try {
        const monitor = await currentMonitor();
        if (disposed) return;
        if (monitor) {
          const availableHeight = Math.floor(monitor.workArea.size.height / monitor.scaleFactor) - 24;
          maxWindowHeight.current = Math.max(1, Math.min(560, availableHeight));
        }
      } catch { /* Rust still clamps the final window size to the work area. */ }
      resize();
    };
    void updateMonitorBounds();
    void getCurrentWindow().onMoved(() => { void updateMonitorBounds(); }).then((unlisten) => {
      if (disposed) unlisten();
      else unlistenMoved = unlisten;
    }).catch(() => {});
    void getCurrentWindow().onScaleChanged(() => { void updateMonitorBounds(); }).then((unlisten) => {
      if (disposed) unlisten();
      else unlistenScale = unlisten;
    }).catch(() => {});
    const observer = new ResizeObserver(resize);
    observer.observe(element);
    observer.observe(card);
    if (sourceElement) observer.observe(sourceElement);
    element.addEventListener('animationend', resize, true);
    element.addEventListener('transitionend', resize, true);
    const mutationObserver = new MutationObserver(resize);
    mutationObserver.observe(element, { childList: true, subtree: true, characterData: true });
    if (sourceElement) {
      mutationObserver.observe(sourceElement, { childList: true, subtree: true, characterData: true });
    }
    return () => {
      disposed = true;
      unlistenMoved?.();
      unlistenScale?.();
      observer.disconnect();
      mutationObserver.disconnect();
      element.removeEventListener('animationend', resize, true);
      element.removeEventListener('transitionend', resize, true);
      if (resizeTimer.current !== null) window.clearTimeout(resizeTimer.current);
      resizeTimer.current = null;
    };
  }, [view, draft]);

  useEffect(() => {
    let disposed = false;
    if (view === 'toolbar') return;
    if (view === 'settings') {
      void invoke<NativeConfig>('get_config').then((value) => {
        if (disposed) return;
        const address = value.apiHost ? { apiHost: value.apiHost, apiPath: value.apiPath } : splitLegacyEndpoint(value.apiUrl ?? '');
        const loadedConfig = { ...DEFAULT_CONFIG, ...address, apiMode: value.apiMode, apiKey: value.apiKey ?? '', apiKeyConfigured: value.apiKeyConfigured ?? false, apiKeyChanged: false, youdaoAppKey: value.youdaoAppKey, youdaoSecret: value.youdaoSecret, model: value.model, targetLanguage: value.targetLanguage, showSelectionToolbar: value.enabled, apiProfiles: value.apiProfiles ?? {}, systemPrompt: value.systemPrompt || DEFAULT_CONFIG.systemPrompt, motionLevel: value.motionLevel ?? 'medium', loadingStyle: value.loadingStyle ?? 'decode', textRevealStyle: value.textRevealStyle ?? 'blur', fontFamily: value.fontFamily ?? 'harmony', fontSize: value.fontSize ?? 16, dictionaryAiMode: value.dictionaryAiMode ?? 'auto', customCacheDir: value.customCacheDir ?? null, readingEngine: value.readingEngine ?? 'system', ttsBaseUrl: value.ttsBaseUrl ?? DEFAULT_CONFIG.ttsBaseUrl, ttsApiKey: value.ttsApiKey ?? '', ttsApiKeyConfigured: value.ttsApiKeyConfigured ?? false, ttsApiKeyChanged: false, ttsModel: value.ttsModel ?? 'tts-1', ttsVoiceUs: value.ttsVoiceUs ?? (value.ttsVoice && value.ttsVoice !== 'alloy' ? value.ttsVoice : DEFAULT_CONFIG.ttsVoiceUs), ttsVoiceUk: value.ttsVoiceUk ?? '', ttsAccent: value.ttsAccent ?? 'us', ttsRate: value.ttsRate ?? 1, ttsAutoPronounce: value.ttsAutoPronounce ?? false, ttsHoverPronounce: value.ttsHoverPronounce ?? false };
        setConfig(loadedConfig);
        setSavedConfig(loadedConfig);
        setActiveMotion(value.motionLevel ?? 'medium');
        setActiveTextRevealStyle(value.textRevealStyle ?? 'blur');
        setModels(value.apiProfiles?.[value.apiMode]?.models ?? []);
        setConfigReady(true);
      }).catch(() => { if (!disposed) setNotice('无法读取本机设置'); });
      return () => { disposed = true; };
    }
    if (view === 'translator') {
      void invoke<NativeConfig>('get_config').then((value) => {
        if (disposed || manualTargetLanguage.current) return;
        const targetLanguage = value.targetLanguage || DEFAULT_CONFIG.targetLanguage;
        selectedTargetLanguage.current = targetLanguage;
        setConfig((current) => ({ ...current, targetLanguage, apiMode: value.apiMode, model: value.model, readingEngine: value.readingEngine ?? 'system', ttsBaseUrl: value.ttsBaseUrl ?? DEFAULT_CONFIG.ttsBaseUrl, ttsApiKey: '', ttsApiKeyConfigured: value.ttsApiKeyConfigured ?? false, ttsApiKeyChanged: false, ttsModel: value.ttsModel ?? 'tts-1', ttsVoiceUs: value.ttsVoiceUs ?? (value.ttsVoice && value.ttsVoice !== 'alloy' ? value.ttsVoice : DEFAULT_CONFIG.ttsVoiceUs), ttsVoiceUk: value.ttsVoiceUk ?? '', ttsAccent: value.ttsAccent ?? 'us', ttsRate: value.ttsRate ?? 1, ttsAutoPronounce: value.ttsAutoPronounce ?? false, ttsHoverPronounce: value.ttsHoverPronounce ?? false }));
      }).catch(() => {});
    }
    const unlistenSelection = listen<{ text: string; new_session?: boolean }>('minitrans://selection', ({ payload }) => {
      if (disposed || !payload?.text) return;
      if (payload.new_session) manualTargetLanguage.current = false;
      const targetLanguage = manualTargetLanguage.current ? selectedTargetLanguage.current : detectSelectionTargetLanguage(payload.text);
      selectedTargetLanguage.current = targetLanguage;
      setDraft(payload.text);
      setConfig((current) => ({ ...current, targetLanguage }));
      if (view === 'translator') void translate(payload.text, targetLanguage, isSentenceSelection(payload.text));
    });
    const unlistenChunk = listen<{ text: string; request_id: number }>('translation://chunk', ({ payload }) => {
      if (disposed || requestId.current !== payload.request_id) return;
      if (payload.text) {
        setTranslationCached(false);
        streamedText.current += payload.text;
        if (streamFlushTimer.current === null) {
          const chunkRequestId = payload.request_id;
          streamFlushTimer.current = window.setTimeout(() => {
            streamFlushTimer.current = null;
            if (requestId.current === chunkRequestId) setTranslation(streamedText.current);
          }, 40);
        }
      }
    });
    return () => {
      disposed = true;
      for (const pending of [unlistenSelection, unlistenChunk]) void pending.then((off) => off());
    };
  }, [view]);

  async function translate(text = draft, targetLanguage = selectedTargetLanguage.current, forceSentenceTranslation = isSentenceSelection(text), forceRefresh = false) {
    const source = text.trim();
    if (!source) { setNotice('先输入或选择一段文字'); return; }
    const previousId = requestId.current;
    const id = ++requestId.current;
    if (previousId > 0) void invoke('cancel_translation', { requestId: previousId }).catch(() => {});
    if (streamFlushTimer.current !== null) {
      window.clearTimeout(streamFlushTimer.current);
      streamFlushTimer.current = null;
    }
    lastHeight.current = 0;
    latestHeight.current = 180;
    if (resizeTimer.current !== null) {
      window.clearTimeout(resizeTimer.current);
      resizeTimer.current = null;
    }
    void invoke('resize_translation_window', { height: 180 }).catch(() => {});
    setBusy(true); streamedText.current = ''; setTranslation(''); setTranslationCached(null); setNotice('');
    try {
      const result = await invoke<TranslationResponse>('translate', { text: source, requestId: id, targetLanguage, forceSentenceTranslation, forceRefresh });
      if (requestId.current === id) {
        if (streamFlushTimer.current !== null) {
          window.clearTimeout(streamFlushTimer.current);
          streamFlushTimer.current = null;
        }
        setTranslation(result.text);
        setTranslationCached(result.cached);
      }
    } catch (error) {
      if (requestId.current === id) { setNotice(String(error)); setTranslationCached(null); }
    } finally {
      if (requestId.current === id) {
        if (streamFlushTimer.current !== null) {
          window.clearTimeout(streamFlushTimer.current);
          streamFlushTimer.current = null;
          setTranslation(streamedText.current);
        }
        setBusy(false);
      }
    }
  }

  async function saveConfig() {
    setNotice('');
    setSaved(false);
    const nativeConfig: NativeConfig = { apiMode: config.apiMode, apiHost: config.apiHost.trim(), apiPath: config.apiPath.trim(), apiKey: config.apiKey.trim(), apiKeyChanged: config.apiKeyChanged, youdaoAppKey: config.youdaoAppKey.trim(), youdaoSecret: config.youdaoSecret.trim(), model: config.model.trim(), targetLanguage: config.targetLanguage, enabled: config.showSelectionToolbar, apiProfiles: config.apiProfiles, systemPrompt: config.systemPrompt, motionLevel: config.motionLevel, loadingStyle: config.loadingStyle, textRevealStyle: config.textRevealStyle, fontFamily: config.fontFamily, fontSize: config.fontSize, dictionaryAiMode: config.dictionaryAiMode, customCacheDir: config.customCacheDir, readingEngine: config.readingEngine, ttsBaseUrl: config.ttsBaseUrl.trim(), ttsApiKey: config.ttsApiKey.trim(), ttsApiKeyChanged: config.ttsApiKeyChanged, ttsModel: config.ttsModel.trim(), ttsVoice: config.ttsVoiceUs.trim(), ttsVoiceUs: config.ttsVoiceUs.trim(), ttsVoiceUk: config.ttsVoiceUk.trim(), ttsAccent: config.ttsAccent, ttsRate: config.ttsRate, ttsAutoPronounce: config.ttsAutoPronounce, ttsHoverPronounce: config.ttsHoverPronounce };
    try {
      await invoke('save_config', { config: nativeConfig, apiKeyChanged: config.apiKeyChanged, ttsApiKeyChanged: config.ttsApiKeyChanged });
      const apiKeyConfigured = config.apiKeyChanged ? Boolean(config.apiKey.trim()) : config.apiKeyConfigured;
      const ttsApiKeyConfigured = config.ttsApiKeyChanged ? Boolean(config.ttsApiKey.trim()) : config.ttsApiKeyConfigured;
      const safeConfig = {
        ...config,
        apiKey: '',
        apiKeyConfigured,
        apiKeyChanged: false,
        ttsApiKey: '',
        ttsApiKeyConfigured,
        ttsApiKeyChanged: false,
        apiProfiles: Object.fromEntries(Object.entries(config.apiProfiles).map(([mode, profile]) => [mode, profile ? { ...profile, apiKey: '', apiKeyConfigured: profile.apiKeyChanged ? Boolean(profile.apiKey?.trim()) : profile.apiKeyConfigured, apiKeyChanged: false } : profile])) as TranslationConfig['apiProfiles'],
      };
      setConfig(safeConfig);
      setSavedConfig(safeConfig);
      setSaved(true);
    } catch (error) { setNotice(`保存失败：${String(error)}`); }
  }

  async function changeCacheDirectory(customCacheDir: string | null): Promise<CacheStorageInfo> {
    const storage = await invoke<CacheStorageInfo>('set_cache_directory', { customCacheDir });
    setConfig((current) => ({ ...current, customCacheDir }));
    setSavedConfig((current) => ({ ...current, customCacheDir }));
    return storage;
  }

  async function fetchModels() {
    setNotice('');
    setFetchingModels(true);
    const apiConfig: NativeConfig = { apiMode: config.apiMode, apiHost: config.apiHost.trim(), apiPath: config.apiPath.trim(), apiKey: config.apiKey.trim(), youdaoAppKey: config.youdaoAppKey.trim(), youdaoSecret: config.youdaoSecret.trim(), model: config.model.trim(), targetLanguage: config.targetLanguage, enabled: config.showSelectionToolbar, apiProfiles: config.apiProfiles };
    try {
      const result = await invoke<string[]>('fetch_models', { config: apiConfig });
      setModels(result);
      setConfig((current) => ({
        ...current,
        apiProfiles: {
          ...current.apiProfiles,
          [current.apiMode]: {
            apiHost: current.apiHost,
            apiPath: current.apiPath,
            apiKey: current.apiKey,
            youdaoAppKey: current.youdaoAppKey,
            youdaoSecret: current.youdaoSecret,
            model: current.model,
            models: result,
          },
        },
      }));
      setNotice(`已获取 ${result.length} 个模型。`);
    } catch (error) { setNotice(String(error)); }
    finally { setFetchingModels(false); }
  }

  async function togglePin() {
    const next = !pinned;
    try {
      await getCurrentWindow().setAlwaysOnTop(next);
      await invoke('set_translation_pinned', { pinned: next });
      setPinned(next);
    } catch (error) { setNotice(String(error)); }
  }

  async function changeTargetLanguage(targetLanguage: string) {
    manualTargetLanguage.current = true;
    selectedTargetLanguage.current = targetLanguage;
    setConfig((current) => ({ ...current, targetLanguage }));
    if (draft.trim()) await translate(draft, targetLanguage, isSentenceSelection(draft));
  }

  if (view === 'toolbar') return <ToolbarView onTranslate={() => { void invoke('show_translation_window').catch((error) => console.error('打开划词翻译卡片失败', error)); }} onExpand={() => { void invoke('show_dictionary_with_selection').catch((error) => console.error('在主窗口展开划词结果失败', error)); }} />;
  if (view === 'settings') return <SettingsView config={config} onCacheDirectoryChanged={changeCacheDirectory} onResetDraft={() => {
    setConfig(savedConfig);
    setModels(savedConfig.apiProfiles[savedConfig.apiMode]?.models ?? []);
    setSaved(false);
    setNotice('');
  }} onChange={(next) => {
    setConfig(next); setSaved(false);
    setModels(next.apiMode === config.apiMode ? models : next.apiProfiles[next.apiMode]?.models ?? []);
    if (next.motionLevel !== config.motionLevel) void invoke('set_motion_level', { level: next.motionLevel }).catch((error) => setNotice(String(error)));
    if (next.loadingStyle !== config.loadingStyle) void invoke('set_loading_style', { style: next.loadingStyle }).catch((error) => setNotice(String(error)));
    if (next.textRevealStyle !== config.textRevealStyle) { document.documentElement.dataset.textRevealStyle = next.textRevealStyle; setActiveTextRevealStyle(next.textRevealStyle); void invoke('set_text_reveal_style', { style: next.textRevealStyle }).catch((error) => setNotice(String(error))); }
    if (next.fontFamily !== config.fontFamily || next.fontSize !== config.fontSize) {
      applyReadingTypography(next.fontFamily, next.fontSize);
      void invoke('set_reading_typography', { family: next.fontFamily, size: next.fontSize }).catch((error) => setNotice(String(error)));
    }
  }} onSave={() => void saveConfig()} saved={saved} notice={notice} ready={configReady} models={models} onModelsChange={setModels} fetchingModels={fetchingModels} onFetchModels={() => void fetchModels()} />;

  return <Card className="lookup-card shadcn-lookup-card" onKeyDown={(event) => { if (event.key === 'Escape') void invoke('hide_main_window'); }}>
    <CardHeader className="lookup-header"><span className="lookup-drag" data-tauri-drag-region><Languages size={17} /> 翻译</span><span className="lookup-drag-handle" data-tauri-drag-region aria-label="拖动窗口" title="拖动窗口"><span>=</span></span><div className="lookup-header-right">
      <Button variant="ghost" size="icon" className={`lookup-pin ${pinned ? 'is-pinned' : ''}`} title={pinned ? '取消置顶' : '置顶窗口'} aria-label={pinned ? '取消置顶' : '置顶窗口'} onClick={() => void togglePin()}>{pinned ? <Pin size={16} /> : <PinOff size={16} />}</Button>
    </div></CardHeader>
    {draft && <div className="lookup-source" title={draft}>{draft}</div>}
    <div className="lookup-language-bar"><span className="lookup-language-source">自动检测</span><span className="lookup-language-arrow">→</span><select aria-label="目标语言" value={config.targetLanguage} onChange={(event) => void changeTargetLanguage(event.target.value)}>{LANGUAGE_OPTIONS.filter((language) => language.value !== 'auto').map((language) => <option key={language.value} value={language.label}>{language.label}</option>)}</select></div>
    <CardContent className="lookup-content"><section ref={resultScrollRef} className="lookup-result-scroll" aria-label="译文" aria-busy={busy} data-waiting={busy && !translation ? 'true' : 'false'}><div ref={resultRef} className="lookup-result-content">{translation ? <div className="translation-output"><AnimatedMarkdown key={`${requestId.current}:${activeTextRevealStyle}`} text={translation} style={activeTextRevealStyle} motion={activeMotion} highlightCore={config.targetLanguage === '中文（简体）' && /^[A-Za-z]+$/.test(draft.trim())} /></div> : (busy ? <TranslationLoading /> : notice ? '' : '选中文字后点击「翻译」')}{notice && <span role="status">{notice}</span>}</div></section></CardContent>
    <Separator />
    <footer className="lookup-footer"><span className="lookup-footer-status">{busy ? <><LoaderCircle size={14} className="spin" /> 翻译中</> : translationCached !== null && <span className={`lookup-cache-status ${translationCached ? 'is-cached' : 'is-online'}`} aria-live="polite">{translationCached ? '已缓存' : '在线'}</span>}</span><div>
      <ReadAloudButton text={draft} settings={config} className="lookup-footer-read-aloud" />
      <Button variant="ghost" size="icon" title="复制译文" aria-label="复制译文" disabled={!translation} onClick={async () => { try { await navigator.clipboard.writeText(translation); setCopied(true); window.setTimeout(() => setCopied(false), 1400); } catch { setNotice('复制失败，请手动选择译文'); } }}>{copied ? <Check size={16} /> : <Copy size={16} />}</Button>
      <Button variant="ghost" size="icon" title="重新翻译" aria-label="重新翻译" disabled={busy || !draft} onClick={() => void translate(draft, selectedTargetLanguage.current, isSentenceSelection(draft), true)}><RotateCw size={16} /></Button>
    </div></footer>
  </Card>;
}

export default App;
