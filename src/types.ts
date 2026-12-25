export type ViewName = 'toolbar' | 'translator' | 'settings';
export type MotionLevel = 'off' | 'low' | 'medium' | 'high';
export type LoadingStyle = 'decode' | 'glide' | 'shimmer' | 'dots';
export type TextRevealStyle = 'blur' | 'scramble' | 'wipe' | 'slide' | 'pop';
export type ReadingFontFamily = 'harmony' | 'system' | 'yahei' | 'pingfang' | 'serif' | 'mono';
export type DictionaryAiMode = 'auto' | 'manual';
export type ReadingEngine = 'system' | 'tts-api';
export type PronunciationAccent = 'uk' | 'us';
export type PronunciationRate = 0.5 | 1 | 1.5;

export const API_PRESETS = {
  'openai-chat': { label: 'OpenAI Chat Completions 兼容', host: 'https://api.openai.com/v1', path: '/chat/completions', model: 'gpt-4o-mini' },
  'openai-responses': { label: 'OpenAI Responses API 兼容', host: 'https://api.openai.com/v1', path: '/responses', model: 'gpt-4o-mini' },
  claude: { label: 'Claude Messages API 兼容', host: 'https://api.anthropic.com/v1', path: '/messages', model: 'claude-sonnet-4-6' },
  gemini: { label: 'Google Gemini API 兼容', host: 'https://generativelanguage.googleapis.com/v1beta', path: '/models/{model}:streamGenerateContent?alt=sse', model: 'gemini-2.5-flash' },
  youdao: { label: '有道智云翻译 API', host: 'https://openapi.youdao.com', path: '/api', model: '有道翻译' },
} as const;

export type ApiMode = keyof typeof API_PRESETS;

export interface ApiProfile {
  apiHost: string;
  apiPath: string;
  apiKey?: string;
  apiKeyConfigured?: boolean;
  apiKeyChanged?: boolean;
  youdaoAppKey: string;
  youdaoSecret: string;
  model: string;
  models: string[];
}

export function splitLegacyEndpoint(endpoint: string) {
  try {
    const url = new URL(endpoint);
    const split = url.pathname.endsWith('/chat/completions') ? url.pathname.length - '/chat/completions'.length : 0;
    return { apiHost: url.origin + url.pathname.slice(0, split), apiPath: url.pathname.slice(split) + url.search };
  } catch { return { apiHost: endpoint, apiPath: '' }; }
}

export interface TranslationConfig {
  motionLevel: MotionLevel;
  loadingStyle: LoadingStyle;
  textRevealStyle: TextRevealStyle;
  fontFamily: ReadingFontFamily;
  fontSize: 14 | 15 | 16 | 18 | 20;
  dictionaryAiMode: DictionaryAiMode;
  customCacheDir: string | null;
  reasoningEnabled: boolean;
  apiMode: ApiMode;
  apiHost: string;
  apiPath: string;
  apiKey: string;
  apiKeyConfigured: boolean;
  apiKeyChanged: boolean;
  youdaoAppKey: string;
  youdaoSecret: string;
  model: string;
  targetLanguage: string;
  launchAtLogin: boolean;
  showSelectionToolbar: boolean;
  apiProfiles: Partial<Record<ApiMode, ApiProfile>>;
  systemPrompt: string;
  readingEngine: ReadingEngine;
  ttsBaseUrl: string;
  ttsApiKey: string;
  ttsApiKeyConfigured: boolean;
  ttsApiKeyChanged: boolean;
  ttsModel: string;
  ttsVoiceUs: string;
  ttsVoiceUk: string;
  ttsAccent: PronunciationAccent;
  ttsRate: PronunciationRate;
  ttsAutoPronounce: boolean;
  ttsHoverPronounce: boolean;
}

export const DEFAULT_SYSTEM_PROMPT = '你是一名专业翻译与词典助手。请自动识别输入内容的语言和类型，按以下规则用 {target_lang} 输出：\n\n【如果输入是单个单词（或极简短语）】\n请按以下结构给出精简词典解析（不要有多余寒暄）：\n先用一句话概括最常见的意思和词性，然后换行列出：\n- **词性**：...\n- **音标**：英 /.../，美 /.../（仅英文单词提供）\n- **常见搭配**：\n  - 搭配1（中文释义）\n  - 搭配2（中文释义）\n  - 搭配3（中文释义）\n- **例句**：英文例句。（中文翻译）\n\n【如果输入是句子或段落】\n请将其准确翻译为自然地道、符合母语者表达习惯的 {target_lang}。不要生硬、不要带有机翻感，保留原文格式、换行及专业术语，仅输出译文，其余任何解释或多余内容一概不输出。';

export interface TranslationEntry {
  source: string;
  translation: string;
  createdAt: number;
}

export const WINDOW_LABELS: Record<ViewName, string> = {
  toolbar: 'toolbar',
  translator: 'translator',
  settings: 'settings',
};

export const DEFAULT_CONFIG: TranslationConfig = {
  motionLevel: 'medium',
  loadingStyle: 'decode',
  textRevealStyle: 'blur',
  fontFamily: 'harmony',
  fontSize: 16,
  dictionaryAiMode: 'auto',
  customCacheDir: null,
  reasoningEnabled: false,
  apiMode: 'openai-chat',
  apiHost: API_PRESETS['openai-chat'].host,
  apiPath: API_PRESETS['openai-chat'].path,
  apiKey: '',
  apiKeyConfigured: false,
  apiKeyChanged: false,
  youdaoAppKey: '',
  youdaoSecret: '',
  model: 'gpt-4o-mini',
  targetLanguage: '中文（简体）',
  launchAtLogin: false,
  showSelectionToolbar: true,
  apiProfiles: {},
  systemPrompt: DEFAULT_SYSTEM_PROMPT,
  readingEngine: 'system',
  ttsBaseUrl: 'https://api.openai.com/v1',
  ttsApiKey: '',
  ttsApiKeyConfigured: false,
  ttsApiKeyChanged: false,
  ttsModel: 'tts-1',
  ttsVoiceUs: 'Beth_v3.1',
  ttsVoiceUk: '',
  ttsAccent: 'us',
  ttsRate: 1,
  ttsAutoPronounce: false,
  ttsHoverPronounce: false,
};

export const LANGUAGE_OPTIONS = [
  { value: 'auto', label: '自动检测' },
  { value: 'zh', label: '中文（简体）' },
  { value: 'en', label: '英语' },
  { value: 'ja', label: '日语' },
  { value: 'ko', label: '韩语' },
  { value: 'fr', label: '法语' },
  { value: 'de', label: '德语' },
] as const;

export const DEFAULT_TRANSLATION: TranslationEntry = {
  source: 'A little progress each day adds up to big results.',
  translation: '每天进步一点点，日积月累就会有很大的收获。',
  createdAt: Date.now(),
};
