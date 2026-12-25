import { useEffect, useRef, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { open, save } from '@tauri-apps/plugin-dialog';
import { BookOpen, Check, Database, Download, Eye, EyeOff, FolderOpen, Languages, MessageSquareText, PanelLeftClose, PanelLeftOpen, Play, RotateCcw, Settings2, SlidersHorizontal, Sparkles, Square, X } from 'lucide-react';
import { API_PRESETS, DEFAULT_SYSTEM_PROMPT, LANGUAGE_OPTIONS, type ApiMode, type DictionaryAiMode, type MotionLevel, type TranslationConfig } from '../types';
import { Button } from '@/components/ui/button';
import { Card, CardContent, CardHeader } from '@/components/ui/card';
import { Input } from '@/components/ui/input';
import { Select } from '@/components/ui/select';
import { Separator } from '@/components/ui/separator';
import { Switch } from '@/components/ui/switch';
import { ScrambledText } from '@/components/AnimatedMarkdown';
import DictionaryTranslation from '@/components/DictionaryTranslation';
import ReadAloudButton from '@/components/ReadAloudButton';

interface SettingsViewProps {
  config: TranslationConfig;
  onCacheDirectoryChanged: (path: string | null) => Promise<{ root: string; dictionaryDir: string; ttsDir: string; source: 'custom' | 'portable' | 'system-fallback' }>;
  onResetDraft: () => void;
  onChange: (config: TranslationConfig) => void;
  onSave: () => void;
  saved: boolean;
  notice: string;
  ready: boolean;
  models: string[];
  onModelsChange: (models: string[]) => void;
  fetchingModels: boolean;
  onFetchModels: () => void;
}

type SettingsCategory = 'dictionary' | 'service' | 'prompt' | 'general' | 'appearance' | 'cache';
type DictionaryStatus = { available: boolean; path: string; message: string; cacheAvailable: boolean };
type DictionaryDownloadProgress = { requestId: number; stage: string; downloadedBytes: number; totalBytes?: number; percent: number; message: string };
type CacheStats = { entries: number; estimatedBytes: number };
type CacheStorageInfo = { root: string; dictionaryDir: string; ttsDir: string; source: 'custom' | 'portable' | 'system-fallback' };
type WordPreview = { words: string[]; duplicates: number; cached: number; pending: number };
type CacheGenerationProgress = { taskId: number; state: string; total: number; completed: number; skippedCached: number; failedWords: string[]; currentWords: string[] };

const SIDEBAR_STORAGE_KEY = 'minitrans-settings-sidebar-collapsed-v2';

function readSidebarExpanded() {
  try {
    const storedCollapsed = window.localStorage.getItem(SIDEBAR_STORAGE_KEY);
    return storedCollapsed === null ? false : storedCollapsed !== 'true';
  }
  catch { return false; }
}

function formatBytes(value: number) {
  if (value <= 0) return '0 MB';
  return `${(value / 1024 / 1024).toFixed(1)} MB`;
}

const CATEGORIES = [
  { id: 'dictionary', label: '词典翻译', icon: BookOpen },
  { id: 'service', label: '翻译服务', icon: Languages },
  { id: 'prompt', label: '提示词', icon: MessageSquareText },
  { id: 'general', label: '常规偏好', icon: SlidersHorizontal },
  { id: 'appearance', label: '外观与动效', icon: Sparkles },
  { id: 'cache', label: '缓存管理', icon: Database },
] as const;

function formatCacheBytes(bytes: number) {
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  return `${(bytes / 1024 / 1024).toFixed(1)} MB`;
}

export default function SettingsView({ config, onCacheDirectoryChanged, onResetDraft, onChange, onSave, saved, notice, ready, models, onModelsChange, fetchingModels, onFetchModels }: SettingsViewProps) {
  const [category, setCategory] = useState<SettingsCategory>('dictionary');
  const [sidebarExpanded, setSidebarExpanded] = useState(readSidebarExpanded);
  const [apiKeyVisible, setApiKeyVisible] = useState(false);
  const [youdaoSecretVisible, setYoudaoSecretVisible] = useState(false);
  const [ttsKeyVisible, setTtsKeyVisible] = useState(false);
  const [ttsTestError, setTtsTestError] = useState('');
  const [previewEpoch, setPreviewEpoch] = useState(0);
  const [dictionaryStatus, setDictionaryStatus] = useState<DictionaryStatus | null>(null);
  const [databasePath, setDatabasePath] = useState('');
  const [dictionaryBusy, setDictionaryBusy] = useState(false);
  const [dictionaryError, setDictionaryError] = useState('');
  const [downloadProgress, setDownloadProgress] = useState<DictionaryDownloadProgress | null>(null);
  const [cacheStats, setCacheStats] = useState<CacheStats | null>(null);
  const [cacheStorage, setCacheStorage] = useState<CacheStorageInfo | null>(null);
  const [cacheBusy, setCacheBusy] = useState(false);
  const [cacheNotice, setCacheNotice] = useState('');
  const [clearCacheDialogOpen, setClearCacheDialogOpen] = useState(false);
  const [clearCacheBusy, setClearCacheBusy] = useState(false);
  const [clearCacheError, setClearCacheError] = useState('');
  const [wordPreview, setWordPreview] = useState<WordPreview | null>(null);
  const [wordConcurrency, setWordConcurrency] = useState(3);
  const [ecdictPreset, setEcdictPreset] = useState<'common' | 'gk' | 'cet4' | 'cet6'>('gk');
  const [cacheGeneration, setCacheGeneration] = useState<CacheGenerationProgress | null>(null);
  const downloadRequestId = useRef(0);
  const clearCacheButtonRef = useRef<HTMLButtonElement>(null);
  const cancelClearCacheButtonRef = useRef<HTMLButtonElement>(null);
  useEffect(() => {
    let disposed = false;
    void invoke<CacheGenerationProgress | null>('cache_generation_status')
      .then((progress) => { if (!disposed && progress) setCacheGeneration(progress); })
      .catch(() => {});
    return () => { disposed = true; };
  }, []);
  useEffect(() => {
    const unlisten = listen<string>('minitrans://navigate-to', ({ payload }) => {
      if (payload === 'dictionary') handleCategoryChange('dictionary');
    });
    return () => { void unlisten.then((off) => off()); };
  }, [category, onResetDraft]);
  useEffect(() => {
    try { window.localStorage.setItem(SIDEBAR_STORAGE_KEY, String(!sidebarExpanded)); }
    catch { /* The layout remains usable when WebView storage is disabled. */ }
  }, [sidebarExpanded]);
  const handleCategoryChange = (nextCategory: SettingsCategory) => {
    if (nextCategory === category) return;
    onResetDraft();
    setCategory(nextCategory);
  };
  useEffect(() => {
    let disposed = false;
    void invoke<DictionaryStatus>('dictionary_status').then((status) => { if (!disposed) setDictionaryStatus(status); }).catch((reason) => { if (!disposed) setDictionaryError(`读取词库状态失败：${String(reason)}`); });
    const unlisten = listen<DictionaryDownloadProgress>('dictionary://download-progress', ({ payload }) => {
      if (payload.requestId === downloadRequestId.current) setDownloadProgress(payload);
    });
    const unlistenStatus = listen<DictionaryStatus>('dictionary://status', ({ payload }) => {
      if (!disposed) setDictionaryStatus(payload);
    });
    return () => { disposed = true; void unlisten.then((off) => off()); void unlistenStatus.then((off) => off()); };
  }, []);
  const refreshCacheStats = async () => {
    try { setCacheStats(await invoke<CacheStats>('cache_management_stats')); }
    catch (reason) { setCacheNotice(`读取 AI 缓存统计失败：${String(reason)}`); }
  };
  const refreshCacheStorage = async () => {
    try { setCacheStorage(await invoke<CacheStorageInfo>('cache_storage_info')); }
    catch (reason) { setCacheNotice(`读取缓存位置失败：${String(reason)}`); }
  };
  useEffect(() => {
    if (category !== 'cache') return;
    void refreshCacheStats();
    void refreshCacheStorage();
    void invoke<CacheGenerationProgress | null>('cache_generation_status')
      .then((progress) => { if (progress) setCacheGeneration(progress); })
      .catch(() => {});
  }, [category]);
  useEffect(() => {
    const unlisten = listen<CacheGenerationProgress>('cache-management://generation-progress', ({ payload }) => {
      setCacheGeneration(payload);
      if (payload.state === 'completed') {
        setCacheNotice('批量缓存生成已完成。');
        void refreshCacheStats();
      } else if (payload.state === 'stopped') void refreshCacheStats();
    });
    return () => { void unlisten.then((off) => off()); };
  }, []);
  useEffect(() => {
    if (!clearCacheDialogOpen) return;
    cancelClearCacheButtonRef.current?.focus();
  }, [clearCacheDialogOpen]);
  useEffect(() => {
    if (!clearCacheDialogOpen) return;
    const handleKeyDown = (event: KeyboardEvent) => {
      if (event.key === 'Escape' && !clearCacheBusy) {
        event.preventDefault();
        setClearCacheDialogOpen(false);
        setClearCacheError('');
        clearCacheButtonRef.current?.focus();
      }
    };
    window.addEventListener('keydown', handleKeyDown);
    return () => window.removeEventListener('keydown', handleKeyDown);
  }, [clearCacheDialogOpen, clearCacheBusy]);
  const update = <K extends keyof TranslationConfig>(key: K, value: TranslationConfig[K]) => onChange({ ...config, [key]: value });
  const updateApiKey = (value: string) => onChange({
    ...config,
    apiKey: value,
    apiKeyChanged: true,
    apiProfiles: {
      ...config.apiProfiles,
      [config.apiMode]: {
        ...(config.apiProfiles[config.apiMode] ?? { apiHost: config.apiHost, apiPath: config.apiPath, youdaoAppKey: config.youdaoAppKey, youdaoSecret: config.youdaoSecret, model: config.model, models }),
        apiKey: value,
        apiKeyChanged: true,
      },
    },
  });
  const preset = API_PRESETS[config.apiMode];
  const preview = config.apiHost.trim().replace(/\/+$/, '') + config.apiPath.trim().split('{model}').join(config.model.trim().replace(/^models\//, '') || '{model}');
  const isDashScopeTts = config.ttsBaseUrl.toLowerCase().includes('aliyuncs.com');
  const activeCategory = CATEGORIES.find((item) => item.id === category)!;
  const dictionaryInitializing = dictionaryStatus?.message.startsWith('正在初始化本地词库') ?? false;

  const downloadDictionary = async () => {
    const requestId = (downloadRequestId.current + 1) >>> 0 || 1;
    downloadRequestId.current = requestId;
    setDictionaryBusy(true);
    setDictionaryError('');
    setDownloadProgress({ requestId, stage: 'starting', downloadedBytes: 0, percent: 0, message: '正在连接 ECDICT 下载源…' });
    try {
      const status = await invoke<DictionaryStatus>('download_import_dictionary', { requestId });
      setDictionaryStatus(status);
    } catch (reason) {
      setDictionaryError(`下载或导入失败：${String(reason)} 请检查网络，或使用下方的本地文件导入。`);
    } finally {
      if (downloadRequestId.current === requestId) setDictionaryBusy(false);
    }
  };
  const cancelDictionaryDownload = async () => {
    const requestId = downloadRequestId.current;
    try { await invoke('cancel_dictionary_download', { requestId }); }
    catch (reason) { setDictionaryError(`取消下载失败：${String(reason)}`); }
  };
  const importDictionary = async () => {
    if (!databasePath.trim()) return;
    setDictionaryBusy(true);
    setDictionaryError('');
    try {
      const status = await invoke<DictionaryStatus>('import_dictionary_db', { path: databasePath.trim() });
      setDictionaryStatus(status);
      setDatabasePath('');
    } catch (reason) {
      setDictionaryError(`导入失败：${String(reason)} 请确认文件是有效的 ECDICT .db 数据库。`);
    } finally { setDictionaryBusy(false); }
  };

  const exportWordCache = async () => {
    setCacheNotice('');
    try {
      const now = new Date();
      const date = `${now.getFullYear()}${String(now.getMonth() + 1).padStart(2, '0')}${String(now.getDate()).padStart(2, '0')}`;
      const path = await save({ defaultPath: `minitrans-word-cache-${date}.json`, filters: [{ name: 'JSON 缓存', extensions: ['json'] }] });
      if (!path) return;
      const count = await invoke<number>('export_word_cache', { path });
      setCacheNotice(`已导出 ${count} 条 AI 缓存记录。`);
    } catch (reason) { setCacheNotice(`导出失败：${String(reason)}`); }
  };
  const importWordCache = async () => {
    setCacheNotice('');
    try {
      const path = await open({ multiple: false, filters: [{ name: 'MiniTrans 缓存 JSON', extensions: ['json'] }] });
      if (!path || Array.isArray(path)) return;
      const result = await invoke<{ inserted: number; updated: number; skipped: number }>('import_word_cache', { path });
      setCacheNotice(`导入完成：新增 ${result.inserted} 条 / 更新 ${result.updated} 条 / 跳过 ${result.skipped} 条。`);
      await refreshCacheStats();
    } catch (reason) { setCacheNotice(`导入失败：${String(reason)}`); }
  };
  const closeClearCacheDialog = () => {
    if (clearCacheBusy) return;
    setClearCacheDialogOpen(false);
    setClearCacheError('');
    clearCacheButtonRef.current?.focus();
  };
  const clearWordCache = async () => {
    if (clearCacheBusy || !cacheStats?.entries) return;
    setClearCacheBusy(true);
    setClearCacheError('');
    try {
      await invoke('clear_word_cache');
      setClearCacheDialogOpen(false);
      setCacheNotice('AI 缓存已清空。');
      await refreshCacheStats();
      clearCacheButtonRef.current?.focus();
    } catch (reason) { setClearCacheError(`清空失败：${String(reason)}`); }
    finally { setClearCacheBusy(false); }
  };
  const chooseWordList = async () => {
    setCacheNotice('');
    try {
      const path = await open({ multiple: false, filters: [{ name: 'UTF-8 词表', extensions: ['txt'] }] });
      if (!path || Array.isArray(path)) return;
      const preview = await invoke<WordPreview>('preview_word_list', { path });
      setWordPreview(preview);
      setCacheGeneration((current) => current && ['running', 'paused', 'stopping'].includes(current.state) ? current : null);
      if (!preview.words.length) setCacheNotice('词表中没有识别到有效词条。');
    } catch (reason) { setCacheNotice(`读取词表失败：${String(reason)}`); }
  };
  const chooseEcdictList = async () => {
    setCacheNotice('');
    try {
      const preview = await invoke<WordPreview>('preview_ecdict_word_list', { preset: ecdictPreset });
      setWordPreview(preview);
      setCacheGeneration((current) => current && ['running', 'paused', 'stopping'].includes(current.state) ? current : null);
      if (!preview.words.length) setCacheNotice('本地 ECDICT 中没有识别到该预设的有效词条。');
    } catch (reason) { setCacheNotice(`读取 ECDICT 词表失败：${String(reason)}`); }
  };
  const startCacheGeneration = async (words = wordPreview?.words ?? []) => {
    if (!words.length) { setCacheNotice('请先载入并预览有效词表。'); return; }
    setCacheBusy(true);
    try {
      const progress = await invoke<CacheGenerationProgress>('start_cache_generation', { words, concurrency: wordConcurrency });
      setCacheGeneration(progress);
      setCacheNotice('批量缓存生成已开始。');
    } catch (reason) { setCacheNotice(`无法开始生成：${String(reason)}`); }
    finally { setCacheBusy(false); }
  };
  const controlCacheGeneration = async (action: 'pause' | 'resume' | 'stop') => {
    if (!cacheGeneration) return;
    try { setCacheGeneration(await invoke<CacheGenerationProgress>('cache_generation_control', { taskId: cacheGeneration.taskId, action })); }
    catch (reason) { setCacheNotice(`任务操作失败：${String(reason)}`); }
  };
  const clearWordPreview = () => {
    setWordPreview(null);
    setCacheNotice('');
    setCacheGeneration((current) => current && ['running', 'paused', 'stopping'].includes(current.state) ? current : null);
  };
  const chooseCacheDirectory = async () => {
    setCacheBusy(true);
    try {
      const path = await open({ directory: true, multiple: false, title: '选择 MiniTrans 缓存目录' });
      if (!path || Array.isArray(path)) return;
      setCacheStorage(await onCacheDirectoryChanged(path));
      setCacheNotice('已切换并迁移缓存，建议重启 MiniTrans 后完全生效。');
      await refreshCacheStats();
    } catch (reason) { setCacheNotice(`切换缓存目录失败：${String(reason)}`); }
    finally { setCacheBusy(false); }
  };
  const restoreDefaultCacheDirectory = async () => {
    setCacheBusy(true);
    try {
      setCacheStorage(await onCacheDirectoryChanged(null));
      setCacheNotice('已切换并迁移缓存，建议重启 MiniTrans 后完全生效。');
      await refreshCacheStats();
    } catch (reason) { setCacheNotice(`恢复默认缓存目录失败：${String(reason)}`); }
    finally { setCacheBusy(false); }
  };
  const openCacheDirectory = async () => {
    try { await invoke('open_cache_directory'); }
    catch (reason) { setCacheNotice(`打开缓存目录失败：${String(reason)}`); }
  };

  const toggleSidebar = () => setSidebarExpanded((expanded) => !expanded);

  return <main className={`settings-window mac-settings-window settings-layout ${sidebarExpanded ? '' : 'settings-sidebar-collapsed'}`}>
    <aside className="settings-sidebar" aria-label="设置分类">
      <div className="settings-sidebar-brand"><span><Settings2 size={20} /></span><strong>MiniTrans 设置</strong><button type="button" className="sidebar-toggle-button" aria-label="收起侧边栏" title="收起侧边栏" onClick={toggleSidebar}><PanelLeftClose size={18} /></button></div>
      <nav className="settings-nav" aria-label="设置页面">
        {CATEGORIES.map(({ id, label, icon: Icon }) => <button key={id} type="button" className={`settings-nav-item ${category === id ? 'active' : ''}`} aria-current={category === id ? 'page' : undefined} onClick={() => handleCategoryChange(id)}><Icon size={19} /><span>{label}</span></button>)}
      </nav>
    </aside>

    <section className="settings-workspace">
      <div className="settings-body mac-settings-body settings-content-scroll">
        <div className={`dictionary-panel ${category === 'dictionary' ? 'active' : 'inactive'}`} aria-hidden={category !== 'dictionary'}><DictionaryTranslation aiMode={config.dictionaryAiMode} motionLevel={config.motionLevel} loadingStyle={config.loadingStyle} textRevealStyle={config.textRevealStyle} model={config.model} readingSettings={config} onToggleSidebar={toggleSidebar} sidebarCollapsed={!sidebarExpanded} isActive={category === 'dictionary'} /></div>

        <div key={category} className={`settings-category-stage ${category === 'dictionary' ? 'settings-category-stage-hidden' : ''}`}>
        {category !== 'dictionary' && <div className="settings-heading mac-settings-heading settings-category-heading">{!sidebarExpanded && <button type="button" className="sidebar-toggle-button sidebar-toggle-floating" aria-label="展开侧边栏" title="展开侧边栏" onClick={toggleSidebar}><PanelLeftOpen size={18} /></button>}<div className="settings-icon"><activeCategory.icon size={19} /></div><div><h1>{activeCategory.label}</h1><p>{category === 'service' ? '选择翻译接口并配置连接信息' : category === 'prompt' ? '自定义翻译与词典回复方式' : category === 'general' ? '调整划词翻译的常规行为' : category === 'appearance' ? '选择界面动效及译文出现方式' : '管理本机 AI 缓存与批量词条讲解'}</p></div></div>}

        {category === 'service' && <Card className="settings-section mac-settings-card shadcn-settings-card settings-category-card" aria-label="翻译服务配置">
          <CardHeader>接口配置</CardHeader>
          <CardContent>
            <div className="mac-setting-row"><label htmlFor="api-mode">API 模式</label><Select id="api-mode" value={config.apiMode} onChange={(event) => {
              const apiMode = event.target.value as ApiMode;
              const next = API_PRESETS[apiMode];
              const profiles = { ...config.apiProfiles, [config.apiMode]: { apiHost: config.apiHost, apiPath: config.apiPath, apiKey: config.apiKey, apiKeyConfigured: config.apiKeyChanged ? Boolean(config.apiKey.trim()) : config.apiKeyConfigured, apiKeyChanged: config.apiKeyChanged, youdaoAppKey: config.youdaoAppKey, youdaoSecret: config.youdaoSecret, model: config.model, models } };
              const restored = profiles[apiMode];
              onChange({ ...config, apiProfiles: profiles, apiMode, apiHost: restored?.apiHost ?? next.host, apiPath: restored?.apiPath ?? next.path, model: restored?.model ?? next.model, apiKey: restored?.apiKey ?? '', apiKeyConfigured: restored?.apiKeyConfigured ?? false, apiKeyChanged: restored?.apiKeyChanged ?? false, youdaoAppKey: restored?.youdaoAppKey ?? '', youdaoSecret: restored?.youdaoSecret ?? '' });
              onModelsChange(restored?.models ?? []);
            }}>{Object.entries(API_PRESETS).map(([mode, entry]) => <option key={mode} value={mode}>{entry.label}</option>)}</Select></div>
            {config.apiMode === 'youdao' ? <>
              <div className="mac-setting-row"><label htmlFor="youdao-app-key">有道应用 ID</label><Input id="youdao-app-key" autoComplete="off" value={config.youdaoAppKey} onChange={(event) => update('youdaoAppKey', event.target.value)} placeholder="有道智云应用 ID" /></div>
              <div className="mac-setting-row"><label htmlFor="youdao-secret">有道应用密钥</label><div className="secret-input-wrap"><Input id="youdao-secret" className="secret-input" type={youdaoSecretVisible ? 'text' : 'password'} autoComplete="off" value={config.youdaoSecret} onChange={(event) => update('youdaoSecret', event.target.value)} placeholder="有道智云应用密钥" /><button type="button" className="secret-toggle" aria-label={youdaoSecretVisible ? '隐藏有道应用密钥' : '显示有道应用密钥'} title={youdaoSecretVisible ? '隐藏密钥' : '显示密钥'} onClick={() => setYoudaoSecretVisible((visible) => !visible)}>{youdaoSecretVisible ? <EyeOff size={16} /> : <Eye size={16} />}</button></div></div>
            </> : <div className="mac-setting-row"><label htmlFor="key">API 密钥</label><div className={`secret-input-wrap${config.apiKeyConfigured || config.apiKeyChanged ? ' has-secret-clear' : ''}`}><Input id="key" className="secret-input" type={apiKeyVisible ? 'text' : 'password'} autoComplete="off" value={config.apiKey} onChange={(event) => updateApiKey(event.target.value)} placeholder={config.apiKeyConfigured ? '已安全保存，留空保持不变' : '输入所选服务的密钥'} />{(config.apiKeyConfigured || config.apiKeyChanged) && <button type="button" className="secret-clear" onClick={() => updateApiKey('')}>清除</button>}<button type="button" className="secret-toggle" aria-label={apiKeyVisible ? '隐藏 API 密钥' : '显示 API 密钥'} title={apiKeyVisible ? '隐藏密钥' : '显示密钥'} onClick={() => setApiKeyVisible((visible) => !visible)}>{apiKeyVisible ? <EyeOff size={16} /> : <Eye size={16} />}</button></div></div>}
            <Separator className="api-key-separator mx-4 !w-[calc(100%-2rem)]" />
            <div className="mac-setting-row"><label htmlFor="api-host">API 主机</label><Input id="api-host" spellCheck={false} value={config.apiHost} onChange={(event) => update('apiHost', event.target.value)} placeholder={preset.host} /></div>
            <div className="mac-setting-row mac-setting-row-path"><label htmlFor="api-path">API 路径</label><div className="api-path"><Input id="api-path" spellCheck={false} value={config.apiPath} onChange={(event) => update('apiPath', event.target.value)} placeholder={preset.path} aria-describedby="api-preview" /><small id="api-preview">预览：{preview || '—'}</small></div></div>
            <div className="mac-setting-row"><label htmlFor="model">模型名称</label><div className="model-picker"><Select id="model" containerClassName="model-list-select-wrap" className="model-list-select" value={models.indexOf(config.model) >= 0 ? config.model : '__custom__'} onChange={(event) => { if (event.target.value !== '__custom__') update('model', event.target.value); }}><option value="__custom__">选择模型</option>{models.map((model) => <option value={model} key={model}>{model}</option>)}</Select><Input aria-label="手动输入模型名称" spellCheck={false} value={config.model} onChange={(event) => update('model', event.target.value)} placeholder={preset.model} /><Button type="button" variant="secondary" className="model-fetch" disabled={!ready || fetchingModels} onClick={onFetchModels}>{fetchingModels ? '获取中…' : '↻ 获取'}</Button></div></div>
            <div className="preference-row mac-preference-row reasoning-setting-row"><div><strong>思考模式（深度推理）</strong><small>关闭可加快翻译与查词响应并节省 Token；仅对支持该参数的模型生效。</small></div><Switch className="mac-switch" checked={config.reasoningEnabled} onCheckedChange={(checked) => update('reasoningEnabled', checked)} /></div>
            <div className="mac-helper-text">切换模式会填入对应默认值并清空待保存的密钥。保存前请核对地址。</div>
          </CardContent>
        </Card>}

        {category === 'prompt' && <Card className="settings-section mac-settings-card shadcn-settings-card system-prompt-card settings-category-card"><CardHeader className="system-prompt-header"><span>System Prompt（系统提示词）</span><Button type="button" variant="ghost" size="sm" className="restore-prompt-button" onClick={() => update('systemPrompt', DEFAULT_SYSTEM_PROMPT)}><RotateCcw size={13} />恢复默认</Button></CardHeader><CardContent><div className="system-prompt-body"><textarea aria-label="System Prompt 系统提示词" className="system-prompt-textarea" value={config.systemPrompt} onChange={(event) => update('systemPrompt', event.target.value)} placeholder="支持使用 {target_lang} 占位符代表目标语言，留空则使用默认提示词" /><small>支持使用 {'{target_lang}'} 占位符代表目标语言</small></div></CardContent></Card>}

        {category === 'general' && <>
          <Card className="settings-section mac-settings-card shadcn-settings-card settings-category-card" aria-label="常规偏好"><CardContent>
          <div className="preference-row mac-preference-row"><div><strong>显示划词工具条</strong><small>选择文本后显示快捷翻译按钮</small></div><Switch className="mac-switch" checked={config.showSelectionToolbar} onCheckedChange={(checked) => update('showSelectionToolbar', checked)} /></div>
          <Separator className="mx-4 !w-[calc(100%-2rem)]" />
          <div className="preference-row mac-preference-row"><label htmlFor="reading-engine">朗读引擎</label><div className="reading-engine-controls"><Select id="reading-engine" containerClassName="settings-select-wrap reading-engine-select-wrap" value={config.readingEngine} onChange={(event) => { setTtsTestError(''); update('readingEngine', event.target.value as TranslationConfig['readingEngine']); }}><option value="system">系统离线语音（默认）</option><option value="tts-api">TTS API</option></Select><ReadAloudButton text="Hello, nice to meet you." settings={config} useDraftConfig className="reading-engine-test-button" buttonLabel="试听" onErrorChange={setTtsTestError} showInlineError={false} /></div></div>
          {ttsTestError && <div className="reading-engine-error" role="alert">{ttsTestError}</div>}
          {config.readingEngine === 'tts-api' && <div className="tts-settings-group">
            <div className="mac-setting-row"><label htmlFor="tts-base-url">API Base / Host</label><Input id="tts-base-url" spellCheck={false} value={config.ttsBaseUrl} onChange={(event) => { const value = event.target.value; const dashScope = value.toLowerCase().includes('aliyuncs.com'); onChange({ ...config, ttsBaseUrl: value, ttsModel: dashScope && config.ttsModel === 'tts-1' ? 'qwen-audio-3.1-tts-flash' : config.ttsModel }); }} placeholder="https://api.openai.com/v1 或 ws-wja85ai0wya3zhr3.cn-beijing.maas.aliyuncs.com" /></div>
            <div className="mac-setting-row"><label htmlFor="tts-api-key">API Key</label><div className={`secret-input-wrap${config.ttsApiKeyConfigured || config.ttsApiKeyChanged ? ' has-secret-clear' : ''}`}><Input id="tts-api-key" className="secret-input" type={ttsKeyVisible ? 'text' : 'password'} autoComplete="new-password" value={config.ttsApiKey} onChange={(event) => onChange({ ...config, ttsApiKey: event.target.value, ttsApiKeyChanged: true })} placeholder={config.ttsApiKeyConfigured ? '已安全保存，留空保持不变' : '留空时自动使用系统离线语音'} />{(config.ttsApiKeyConfigured || config.ttsApiKeyChanged) && <button type="button" className="secret-clear" onClick={() => onChange({ ...config, ttsApiKey: '', ttsApiKeyChanged: true, ttsApiKeyConfigured: false })}>清除</button>}<button type="button" className="secret-toggle" aria-label={ttsKeyVisible ? '隐藏 TTS API Key' : '显示 TTS API Key'} title={ttsKeyVisible ? '隐藏密钥' : '显示密钥'} onClick={() => setTtsKeyVisible((visible) => !visible)}>{ttsKeyVisible ? <EyeOff size={16} /> : <Eye size={16} />}</button></div></div>
            <div className="mac-setting-row"><label htmlFor="tts-model">模型名</label><Input id="tts-model" value={isDashScopeTts && config.ttsModel === 'tts-1' ? 'qwen-audio-3.1-tts-flash' : config.ttsModel} onChange={(event) => update('ttsModel', event.target.value)} placeholder={isDashScopeTts ? 'qwen-audio-3.1-tts-flash' : 'tts-1'} /></div>
            <div className="mac-setting-row"><label htmlFor="tts-voice-us">美音音色 ID</label><Input id="tts-voice-us" list="tts-us-voice-presets" value={config.ttsVoiceUs} onChange={(event) => update('ttsVoiceUs', event.target.value)} placeholder="Beth_v3.1" /><datalist id="tts-us-voice-presets"><option value="Beth_v3.1" /><option value="longanhuan_v3.1" /></datalist></div>
            <div className="mac-setting-row"><label htmlFor="tts-voice-uk">英音音色 ID</label><Input id="tts-voice-uk" value={config.ttsVoiceUk} onChange={(event) => update('ttsVoiceUk', event.target.value)} placeholder={`留空时使用美音：${config.ttsVoiceUs || 'Beth_v3.1'}`} /></div>
            <small className="mac-helper-text">密钥保存在 Windows 凭据管理器中，config.json 不保存密钥明文。</small>
          </div>}
          <div className="preference-row mac-preference-row"><div><strong>发音速度</strong><small>全局朗读速度</small></div><div className="motion-segmented" role="group" aria-label="发音速度">{([{ value: 0.5, label: '0.5x' }, { value: 1, label: '1.0x' }, { value: 1.5, label: '1.5x' }] as const).map((option) => <button key={option.value} type="button" aria-pressed={config.ttsRate === option.value} className={config.ttsRate === option.value ? 'selected' : ''} onClick={() => update('ttsRate', option.value)}>{option.label}</button>)}</div></div>
          <div className="preference-row mac-preference-row"><div><strong>默认发音</strong><small>英音优先使用英音 ID，留空回退美音</small></div><div className="motion-segmented" role="group" aria-label="默认发音">{([{ value: 'uk', label: '英音' }, { value: 'us', label: '美音' }] as const).map((option) => <button key={option.value} type="button" aria-pressed={config.ttsAccent === option.value} className={config.ttsAccent === option.value ? 'selected' : ''} onClick={() => update('ttsAccent', option.value)}>{option.label}</button>)}</div></div>
          <div className="preference-row mac-preference-row"><div><strong>自动发音</strong><small>按回车或点击查询后朗读结果，英文优先</small></div><Switch className="mac-switch" checked={config.ttsAutoPronounce} onCheckedChange={(checked) => update('ttsAutoPronounce', checked)} /></div>
          <div className="preference-row mac-preference-row"><div><strong>鼠标悬停发音</strong><small>悬停朗读图标 200ms 后播放一次</small></div><Switch className="mac-switch" checked={config.ttsHoverPronounce} onCheckedChange={(checked) => update('ttsHoverPronounce', checked)} /></div>
          <Separator className="mx-4 !w-[calc(100%-2rem)]" />
          <div className="preference-row mac-preference-row"><label htmlFor="target-language">默认目标语言</label><Select id="target-language" containerClassName="settings-select-wrap target-language-select-wrap" className="target-language-select" value={config.targetLanguage} onChange={(event) => update('targetLanguage', event.target.value)}>{LANGUAGE_OPTIONS.filter((item) => item.value !== 'auto').map((item) => <option key={item.value} value={item.label}>{item.label}</option>)}</Select></div>
          <div className="preference-row mac-preference-row dictionary-ai-mode-row"><div><strong>AI 词典讲解</strong><small>本地词条命中后的讲解方式</small></div><div className="motion-segmented" role="group" aria-label="AI 词典讲解方式">{([{ value: 'auto', label: '自动讲解' }, { value: 'manual', label: '手动触发' }] as const).map((option) => <button key={option.value} type="button" aria-pressed={config.dictionaryAiMode === option.value} className={config.dictionaryAiMode === option.value ? 'selected' : ''} onClick={() => update('dictionaryAiMode', option.value as DictionaryAiMode)}>{option.label}</button>)}</div></div>
          </CardContent></Card>
          <section className="local-dictionary-card settings-category-card local-dictionary-settings-card" aria-label="本地词库管理">
            <div className="local-dictionary-heading"><div className="local-dictionary-icon"><Database size={17} /></div><div><strong>本地词库（ECDICT）</strong><small>{dictionaryStatus?.available ? '本地查询已启用' : dictionaryStatus?.message ?? '正在检查词库状态…'}</small></div><span className={`local-dictionary-badge ${dictionaryStatus?.available ? 'ready' : ''}`}>{dictionaryStatus?.available ? '已导入' : dictionaryInitializing ? '初始化中' : '未导入'}</span></div>
            <div className="local-dictionary-meta"><span>AI 缓存</span><span>{dictionaryStatus?.cacheAvailable ? '可用' : '暂不可用'}</span></div>
            {dictionaryStatus?.path && <small className="local-dictionary-path" title={dictionaryStatus.path}>{dictionaryStatus.path}</small>}
            <Button type="button" variant={dictionaryStatus?.available ? 'secondary' : 'default'} className={`local-dictionary-download ${dictionaryStatus?.available ? 'local-dictionary-download-secondary' : ''}`} disabled={dictionaryBusy || dictionaryInitializing} onClick={() => void downloadDictionary()}><Download size={15} />{dictionaryBusy && downloadProgress?.stage !== 'idle' ? '下载 / 导入处理中…' : dictionaryStatus?.available ? '更新 / 重新下载 ECDICT（约 207 MB）' : '下载并导入 ECDICT（约 207 MB）'}</Button>
            {downloadProgress && <div className="dictionary-download-progress" role="status"><div className="dictionary-progress-copy"><span>{downloadProgress.message}</span>{dictionaryBusy && <Button type="button" variant="ghost" size="sm" className="dictionary-cancel-button" onClick={() => void cancelDictionaryDownload()}><X size={14} />取消</Button>}</div><div className="dictionary-progress-track"><span style={{ width: `${Math.max(0, Math.min(100, downloadProgress.percent))}%` }} /></div><small>{downloadProgress.percent}%{downloadProgress.stage === 'downloading' && ` · ${formatBytes(downloadProgress.downloadedBytes)} / ${downloadProgress.totalBytes ? formatBytes(downloadProgress.totalBytes) : '计算中'}`}</small></div>}
            {dictionaryError && <p className="local-dictionary-error" role="alert">{dictionaryError}</p>}
            <div className="local-dictionary-manual"><label htmlFor="ecdict-manual-path">手动导入数据库</label><div><Input id="ecdict-manual-path" spellCheck={false} value={databasePath} onChange={(event) => setDatabasePath(event.target.value)} placeholder="粘贴 ecdict.db 完整路径" /><Button type="button" variant="secondary" disabled={!databasePath.trim() || dictionaryBusy || dictionaryInitializing} onClick={() => void importDictionary()}>{dictionaryBusy ? '处理中…' : '导入词库'}</Button></div></div>
          </section>
        </>}

        {category === 'appearance' && <Card className="settings-section mac-settings-card shadcn-settings-card settings-category-card" aria-label="外观与动效"><CardContent>
          <div className="preference-row mac-preference-row motion-level-row"><div><strong>动效强度</strong></div><div className="motion-segmented" role="group" aria-label="动效强度">{([{ value: 'off', label: '关闭' }, { value: 'low', label: '弱' }, { value: 'medium', label: '标准' }, { value: 'high', label: '强' }] as const).map((option) => <button key={option.value} type="button" aria-pressed={config.motionLevel === option.value} className={config.motionLevel === option.value ? 'selected' : ''} onClick={() => update('motionLevel', option.value as MotionLevel)}>{option.label}</button>)}</div></div>
          <div className="preference-row mac-preference-row"><label htmlFor="reading-font-family">字体</label><Select id="reading-font-family" containerClassName="settings-select-wrap reading-font-select-wrap" value={config.fontFamily} onChange={(event) => update('fontFamily', event.target.value as TranslationConfig['fontFamily'])}><option value="harmony">鸿蒙字体</option><option value="system">系统默认</option><option value="yahei">微软雅黑</option><option value="pingfang">苹方 / 思源黑体</option><option value="serif">衬线体</option><option value="mono">等宽字体</option></Select></div>
          <div className="preference-row mac-preference-row"><label htmlFor="reading-font-size">字号</label><Select id="reading-font-size" containerClassName="settings-select-wrap reading-size-select-wrap" value={String(config.fontSize)} onChange={(event) => update('fontSize', Number(event.target.value) as TranslationConfig['fontSize'])}>{[14, 15, 16, 18, 20].map((size) => <option key={size} value={size}>{size}px</option>)}</Select></div>
          <div className="preference-row mac-preference-row"><div className="motion-setting-label"><label htmlFor="text-reveal-style">译文动效</label><small>译文到达后的段落入场效果</small></div><div className="text-reveal-control"><button type="button" className="reveal-preview-button" title="重播译文动效预览" aria-label="重播译文动效预览" onClick={() => setPreviewEpoch((epoch) => epoch + 1)}><span key={previewEpoch} className={`reveal-preview reveal-preview-${config.textRevealStyle}`}>{config.textRevealStyle === 'scramble' ? <ScrambledText text="译文预览" motion={config.motionLevel} /> : '译文预览'}</span></button><Select id="text-reveal-style" containerClassName="settings-select-wrap text-reveal-select-wrap" className="text-reveal-select" value={config.textRevealStyle} onChange={(event) => update('textRevealStyle', event.target.value as TranslationConfig['textRevealStyle'])}><option value="blur">墨水对焦</option><option value="scramble">乱码解码</option><option value="wipe">光斑揭开</option><option value="slide">字幕上推</option><option value="pop">气泡微弹</option></Select></div></div>
          <div className="preference-row mac-preference-row"><div className="motion-setting-label"><label htmlFor="loading-style">加载动画</label><small>等待译文期间的流式文字效果</small></div><Select id="loading-style" containerClassName="settings-select-wrap loading-style-select-wrap" className="loading-style-select" value={config.loadingStyle} onChange={(event) => update('loadingStyle', event.target.value as TranslationConfig['loadingStyle'])}><option value="decode">字符解码</option><option value="glide">跨语滑翔</option><option value="shimmer">扫光骨架</option><option value="dots">灵动气泡</option></Select></div>
        </CardContent></Card>}

        {category === 'cache' && <div className="cache-management-page settings-category-card">
          <Card className="settings-section mac-settings-card shadcn-settings-card cache-management-card" aria-label="缓存存储位置"><CardHeader><span>存储位置</span>{cacheStorage && <span className="cache-location-source">{cacheStorage.source === 'custom' ? '自定义目录' : cacheStorage.source === 'portable' ? '安装目录（便携）' : '系统默认（兜底）'}</span>}</CardHeader><CardContent>
            <p className="cache-storage-path" title={cacheStorage?.root ?? ''}>{cacheStorage?.root ?? '正在读取实际缓存路径…'}</p>
            <p className="cache-management-description">词典与 AI 缓存保存在 dictionary 子目录，TTS 音频保存在 tts 子目录。</p>
            <div className="cache-management-actions"><Button type="button" variant="secondary" disabled={cacheBusy} onClick={() => void chooseCacheDirectory()}><FolderOpen size={15} />更改目录</Button><Button type="button" variant="secondary" disabled={cacheBusy || !config.customCacheDir} onClick={() => void restoreDefaultCacheDirectory()}><RotateCcw size={14} />恢复默认</Button><Button type="button" variant="secondary" className="cache-refresh-button" onClick={() => void openCacheDirectory()}><FolderOpen size={14} />打开目录</Button></div>
          </CardContent></Card>

          <Card className="settings-section mac-settings-card shadcn-settings-card cache-management-card" aria-label="AI 缓存管理"><CardHeader><span>AI 缓存</span><span className="cache-management-count">{cacheStats ? `${cacheStats.entries} 条 / ${formatCacheBytes(cacheStats.estimatedBytes)}` : '统计读取中…'}</span></CardHeader><CardContent>
            <p className="cache-management-description">包含词典讲解、划词翻译与句子工具缓存。导出文件仅含缓存表记录，不包含 API Key、请求地址或本机设置。</p>
            <div className="cache-management-actions cache-primary-actions"><div className="cache-primary-actions-left"><Button type="button" variant="secondary" disabled={cacheBusy} onClick={() => void exportWordCache()}><Download size={15} />导出 JSON</Button><Button type="button" variant="secondary" disabled={cacheBusy} onClick={() => void importWordCache()}>导入并合并</Button><Button type="button" variant="secondary" className="cache-refresh-button" disabled={cacheBusy} onClick={() => void refreshCacheStats()}>刷新统计</Button></div><Button ref={clearCacheButtonRef} type="button" variant="ghost" className="cache-clear-button" disabled={cacheBusy || clearCacheBusy || !cacheStats?.entries} onClick={() => { setClearCacheError(''); setClearCacheDialogOpen(true); }}>清空 AI 缓存</Button></div>
          </CardContent></Card>

          <Card className="settings-section mac-settings-card shadcn-settings-card cache-management-card" aria-label="批量预生成词典讲解"><CardHeader>批量预生成缓存</CardHeader><CardContent>
            <p className="cache-management-description">选择 UTF-8、逗号或换行分隔的 .txt 词表，或从只读 ECDICT 载入内置词表（日常常用 / 高考 / 四级 / 六级）。使用当前 AI 服务按通用词典模式生成，并复用统一缓存 key。</p>
            <div className="cache-management-actions cache-generation-actions"><div className="cache-source-actions"><Button type="button" variant="secondary" disabled={cacheBusy || cacheGeneration?.state === 'running'} onClick={() => void chooseWordList()}>选择 .txt 词表</Button><label className="cache-concurrency-label cache-word-preset-label">词表<select aria-label="ECDICT 内置词表" value={ecdictPreset} disabled={cacheBusy || cacheGeneration?.state === 'running'} onChange={(event) => setEcdictPreset(event.target.value as typeof ecdictPreset)}><option value="common">日常常用单词</option><option value="gk">高考单词</option><option value="cet4">四级</option><option value="cet6">六级</option></select></label><Button type="button" variant="secondary" disabled={cacheBusy || cacheGeneration?.state === 'running'} onClick={() => void chooseEcdictList()}>载入词表</Button></div><label className="cache-concurrency-label">并发<select value={wordConcurrency} onChange={(event) => setWordConcurrency(Number(event.target.value))}>{[1, 2, 3, 4, 5].map((value) => <option key={value} value={value}>{value}</option>)}</select></label></div>
            {wordPreview && <div className="cache-word-preview"><strong>已识别 {wordPreview.words.length} 个词</strong><span>跳过 {wordPreview.duplicates} 个重复项，其中 {wordPreview.cached} 个已命中缓存，待生成 {wordPreview.pending} 个</span><small>预览：{wordPreview.words.slice(0, 10).join('、') || '无'}</small><div className="cache-management-actions cache-preview-actions"><Button type="button" disabled={!wordPreview.pending || cacheBusy || cacheGeneration?.state === 'running'} onClick={() => void startCacheGeneration()}><Play size={14} />开始生成</Button><Button type="button" variant="secondary" className="cache-refresh-button" disabled={cacheBusy || ['running', 'paused', 'stopping'].includes(cacheGeneration?.state ?? '')} onClick={clearWordPreview}>清空</Button></div></div>}
            {cacheGeneration && <div className="cache-generation-progress" role="status"><div className="cache-generation-summary"><strong>{cacheGeneration.state === 'running' ? '正在生成' : cacheGeneration.state === 'paused' ? '已暂停' : cacheGeneration.state === 'stopping' ? '正在停止' : cacheGeneration.state === 'stopped' ? '已停止' : '任务完成'}</strong><span>{cacheGeneration.total} 总数 / {cacheGeneration.completed} 已完成 / {cacheGeneration.skippedCached} 跳过（已缓存） / {cacheGeneration.failedWords.length} 失败</span></div><div className="cache-generation-track"><span style={{ width: `${cacheGeneration.total ? Math.min(100, cacheGeneration.completed / cacheGeneration.total * 100) : 0}%` }} /></div><small>当前：{cacheGeneration.currentWords.join('、') || '—'}</small>{cacheGeneration.failedWords.length > 0 && <small className="cache-generation-failures">失败词条：{cacheGeneration.failedWords.slice(0, 30).join('、')}{cacheGeneration.failedWords.length > 30 ? '…' : ''}</small>}<div className="cache-management-actions">{cacheGeneration.state === 'running' && <Button type="button" variant="secondary" onClick={() => void controlCacheGeneration('pause')}>暂停</Button>}{cacheGeneration.state === 'paused' && <Button type="button" variant="secondary" onClick={() => void controlCacheGeneration('resume')}>继续</Button>}{['running', 'paused'].includes(cacheGeneration.state) && <Button type="button" variant="ghost" onClick={() => void controlCacheGeneration('stop')}><Square size={13} />停止</Button>}{cacheGeneration.failedWords.length > 0 && ['completed', 'stopped'].includes(cacheGeneration.state) && <Button type="button" variant="secondary" onClick={() => void startCacheGeneration(cacheGeneration.failedWords)}>重试失败项</Button>}</div></div>}
          </CardContent></Card>
          {cacheNotice && <p className="cache-management-notice" role="status">{cacheNotice}</p>}
        </div>}
        </div>
      </div>

      {clearCacheDialogOpen && <div className="cache-clear-dialog-overlay" onMouseDown={(event) => { if (event.target === event.currentTarget) closeClearCacheDialog(); }}>
        <section className="cache-clear-dialog" role="dialog" aria-modal="true" aria-labelledby="cache-clear-dialog-title" aria-describedby="cache-clear-dialog-description" onMouseDown={(event) => event.stopPropagation()}>
          <h2 id="cache-clear-dialog-title">确认清空 AI 缓存？</h2>
          <p id="cache-clear-dialog-description">将删除本机保存的 {cacheStats?.entries ?? 0} 条 AI 缓存（约 {formatCacheBytes(cacheStats?.estimatedBytes ?? 0)}），包含词典讲解、划词翻译与句子工具缓存。此操作无法撤销，建议先导出 JSON 备份。</p>
          {clearCacheError && <p className="cache-clear-dialog-error" role="alert">{clearCacheError}</p>}
          <div className="cache-clear-dialog-actions">
            <Button ref={cancelClearCacheButtonRef} type="button" variant="secondary" disabled={clearCacheBusy} onClick={closeClearCacheDialog}>取消</Button>
            <Button type="button" variant="ghost" className="cache-clear-confirm-button" disabled={clearCacheBusy} aria-busy={clearCacheBusy} onClick={() => void clearWordCache()}>{clearCacheBusy ? '正在清空…' : '确认清空'}</Button>
          </div>
        </section>
      </div>}

      {category !== 'dictionary' && category !== 'cache' && <footer className="settings-footer mac-settings-footer settings-side-footer"><span key={`${notice}-${saved}-${ready}`} className="settings-status settings-feedback-enter" role="status">{notice || (ready ? '设置仅保存在本机' : '正在读取设置…')}</span><Button className="save-button mac-save-button" disabled={!ready} onClick={onSave}>{saved ? <><Check size={15} />已保存</> : '保存设置'}</Button></footer>}
    </section>
  </main>;
}
