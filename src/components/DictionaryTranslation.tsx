import { Children, cloneElement, isValidElement, useEffect, useLayoutEffect, useRef, useState, type KeyboardEvent, type ReactElement, type ReactNode } from 'react';
import { BookOpen, Check, Copy, Eraser, PanelLeftOpen, Pin, PinOff, RefreshCw, Sparkles } from 'lucide-react';
import ReactMarkdown, { type Components } from 'react-markdown';
import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { getCurrentWindow } from '@tauri-apps/api/window';
import { Button } from '@/components/ui/button';
import { Select } from '@/components/ui/select';
import AnimatedMarkdown from '@/components/AnimatedMarkdown';
import TranslationLoading from '@/components/TranslationLoading';
import ReadAloudButton from '@/components/ReadAloudButton';
import type { DictionaryAiMode, DictionaryDifficulty, LoadingStyle, MotionLevel, TextRevealStyle, TranslationConfig } from '@/types';

type DictionaryEntry = {
  word: string;
  shortDef: string;
  definitions?: { pos: string; meaning: string }[];
  translation?: string;
  phonetic?: string;
  uk_phonetic: string;
  us_phonetic: string;
  tags: string[];
  word_forms: string;
  summary: string;
  summary_highlight: string;
  context_tips: string[];
  collocations: { phrase: string; note: string }[];
  phrases: { en: string; zh: string }[];
  synonyms: { word: string; pos: string; meaning: string }[];
  etymology: string;
};

type DictionaryTab = 'phrases' | 'synonyms' | 'etymology';
type TranslationStyle = 'general' | 'conversational' | 'professional' | 'friendly';

const TRANSLATION_STYLES: { id: TranslationStyle; label: string; instruction: string }[] = [
  { id: 'general', label: '通用', instruction: '采用通用风格，准确自然地传达原意。' },
  { id: 'conversational', label: '口语化', instruction: '采用自然口语风格，表达简洁流畅，避免生硬书面语。' },
  { id: 'professional', label: '专业的', instruction: '采用专业、严谨的表达，准确处理专业术语。' },
  { id: 'friendly', label: '友好的', instruction: '采用亲切友好的表达，语气温和自然。' },
];

const DIFFICULTY_LABELS: Record<DictionaryDifficulty, string> = {
  normal: '普通模式',
  elementary: '小学英语词典',
  middle: '初中英语词典',
  high: '高中英语词典',
  university: '大学英语词典',
};

const DIFFICULTY_PRESENTATION: Record<DictionaryDifficulty, { subtitle: string; loading: string; lookupLoading: string; highlight: string }> = {
  normal: { subtitle: '日常词义、常用表达与自然例句', loading: 'AI 正在整理日常释义与例句…', lookupLoading: '正在整理日常释义与用法…', highlight: '常用表达' },
  elementary: { subtitle: '用通俗短句掌握核心词义与基础搭配', loading: 'AI 正在整理基础释义与简单例句…', lookupLoading: '正在整理基础释义与简单用法…', highlight: '记忆提示 / 短语' },
  middle: { subtitle: '面向初中阅读的词义、词形与高频搭配', loading: 'AI 正在整理初中词义与高频搭配…', lookupLoading: '正在整理初中词义与词形…', highlight: '高频搭配 / 易错点' },
  high: { subtitle: '面向高中阅读、完形与高考词汇的语境讲解', loading: 'AI 正在整理高考考点与语境…', lookupLoading: '正在整理高中释义与语境用法…', highlight: '高考考点 / 搭配' },
  university: { subtitle: '面向四六级、考研与学术阅读的词义辨析', loading: 'AI 正在整理词义辨析与高阶搭配…', lookupLoading: '正在整理进阶释义与学术用法…', highlight: '进阶辨析 / 搭配' },
};

function isLongTextQuery(text: string) {
  return /[.!?;。！？\n]/u.test(text) || Array.from(text).length >= 24 || text.split(/\s+/u).filter(Boolean).length >= 7;
}

function hasChineseSentenceSyntax(text: string) {
  const normalized = text.trim().replace(/\s+/gu, '');
  const hanCount = Array.from(normalized.matchAll(/\p{Script=Han}/gu)).length;
  if (hanCount < 3) return false;

  const hasSubject = /^(?:我|你|他|她|它|咱|咱们|我们|你们|他们|她们|它们)/u.test(normalized);
  const hasPredicate = /(?:没有|不会|不能|不是|不想|不要|没|不|是|有|在|会|能|要|想|喜欢|爱|吃|喝|去|来|做|觉得|知道|看到|听到|读|写|工作|学习|很好|不错|吗|呢|吧)/u.test(normalized);
  if (hasSubject && hasPredicate) return true;

  return hanCount >= 5 && /(?:没有|不会|不能|不是|不想|正在|已经|曾经|将要|需要|喜欢|觉得|知道|看到|听到|想要|吃饭|喝水|下雨|上班|完成|开始|到了|了吗|过了)/u.test(normalized);
}

function hasChineseCharacters(text: string) {
  return /[\u3400-\u4dbf\u4e00-\u9fff\uf900-\ufaff]/u.test(text);
}

const FIXED_DICTIONARY_PHRASES = new Set([
  'a lot of', 'as well as', 'according to', 'because of', 'by the way', 'in front of',
  'look forward to', 'once upon a time', 'out of date', 'take care of', 'the day before',
]);

const RECOMMENDED_TERMS: Record<DictionaryDifficulty, string[]> = {
  normal: ['serendipity', 'once in a blue moon', 'cozy', 'wanderlust', 'break a leg', 'figure out', 'kindred spirit'],
  elementary: ['rainbow', 'brave', 'together', 'look after', 'have fun', 'wonderful', 'step by step'],
  middle: ['give up', 'be used to', 'achieve', 'confidence', 'take part in', 'deal with', 'make a difference'],
  high: ['break a leg', 'address', 'figure out', 'serendipity', 'take off', 'account for', 'come across'],
  university: ['nuance', 'paradigm', 'serendipity', 'contemplate', 'underscore', 'ambiguous', 'in retrospect'],
};

function chooseRecommendedTerms(difficulty: DictionaryDifficulty) {
  const pool = [...(RECOMMENDED_TERMS[difficulty] ?? RECOMMENDED_TERMS.high)];
  for (let index = pool.length - 1; index > 0; index -= 1) {
    const swap = Math.floor(Math.random() * (index + 1));
    [pool[index], pool[swap]] = [pool[swap], pool[index]];
  }
  return pool.slice(0, 3);
}

function getTimeGreeting() {
  const hour = new Date().getHours();
  if (hour < 11) return '早安，今天想弄懂哪个词？';
  if (hour < 18) return '午后查词，顺手记一个表达';
  return '夜深了，还有哪个词拿不准？';
}

function isSentenceCandidate(text: string) {
  const normalized = text.trim().toLowerCase().replace(/\s+/gu, ' ');
  if (hasChineseSentenceSyntax(normalized)) return true;
  const words = normalized.match(/[a-z]+(?:['’-][a-z]+)*/gu) ?? [];
  if (hasSentenceSyntax(normalized)) return true;
  return words.length >= 3 && !FIXED_DICTIONARY_PHRASES.has(normalized);
}

function hasSentenceSyntax(text: string) {
  const normalized = text.trim().toLowerCase().replace(/\s+/gu, ' ');
  const subject = /^(?:i|you|he|she|we|they|it)\b/u.test(normalized);
  const verb = /\b(?:am|is|are|was|were|do|does|did|don't|doesn't|didn't|like|likes|love|loves|hate|hates|want|wants|need|needs|have|has|can|could|will|would|should|go|goes|went|feel|feels|know|knows|think|thinks|see|sees|make|makes|give|gives)\b/u.test(normalized);
  const interrogativeClause = /^(?:what|where|when|why|who|how)\b/u.test(normalized) && /\b(?:am|is|are|was|were|do|does|did|can|could|will|would|have|has)\b/u.test(normalized);
  return (subject && verb) || interrogativeClause;
}

function targetLanguageForTranslation(text: string, direction: string) {
  // Chinese input is always a Chinese-to-English request, even if the visible
  // direction selector is still set to the bidirectional or reverse option.
  if (hasChineseCharacters(text)) return '英语';
  if (direction === '汉译英') return '英语';
  if (direction === '英译汉') return '中文（简体）';
  return '中文（简体）';
}

const EMPTY_ENTRY: DictionaryEntry = {
  word: '', shortDef: '', uk_phonetic: '', us_phonetic: '', tags: [], word_forms: '', summary: '', summary_highlight: '', context_tips: [], collocations: [], phrases: [], synonyms: [], etymology: '',
};

type ExplanationChunk = { request_id: number; text: string };
type ExplanationResult = { text: string; cached: boolean };
type ExpressionCorrection = { hasError: boolean; original: string; problematicText: string | null; corrected: string; reason: string };
type SentenceToolKind = 'grammar' | 'upgrade';
type WritingUpgrade = { label: string; text: string; explanation: string };
type SentenceToolResult = { tool: SentenceToolKind; markdown: string | null; versions: WritingUpgrade[] };
type SentenceToolPanel = { tool: SentenceToolKind; status: 'loading' } | { tool: SentenceToolKind; status: 'error'; error: string } | { tool: SentenceToolKind; status: 'ready'; result: SentenceToolResult };

function sanitizeExplanation(markdown: string) {
  return markdown.replace(/\[\[[^\]\r\n]*(?:\]\]|$)/gu, '').trim();
}

function renderProblematicText(original: string, problematicText: string | null) {
  if (!problematicText) return original;
  const start = original.indexOf(problematicText);
  if (start < 0) return original;
  const end = start + problematicText.length;
  return <>{original.slice(0, start)}<mark className="dictionary-correction-mark">{problematicText}</mark>{original.slice(end)}</>;
}

function sanitizeExplanationStream(markdown: string) {
  let output = '';
  let rest = markdown;
  while (true) {
    const start = rest.indexOf('[[');
    if (start < 0) return output + rest;
    output += rest.slice(0, start);
    const end = rest.indexOf(']]', start + 2);
    if (end < 0) return output;
    rest = rest.slice(end + 2);
  }
}

function stableCoreHighlights(markdown: string, streaming: boolean) {
  if (!streaming) return markdown;
  const markers = [...markdown.matchAll(/==/gu)];
  if (markers.length % 2 === 0) return markdown;
  return markdown.slice(0, markers[markers.length - 1].index);
}

function renderCoreHighlights(children: ReactNode): ReactNode {
  const renderText = (text: string, keyPrefix: string) => {
    const rendered: ReactNode[] = [];
    const marker = /==([\s\S]*?)==/gu;
    let offset = 0;
    let match: RegExpExecArray | null;
    while ((match = marker.exec(text))) {
      if (match.index > offset) rendered.push(text.slice(offset, match.index));
      rendered.push(<mark className="dictionary-core-highlight" key={`${keyPrefix}-${match.index}`}>{match[1]}</mark>);
      offset = marker.lastIndex;
    }
    if (offset < text.length) rendered.push(text.slice(offset));
    return rendered;
  };
  if (typeof children === 'string') return renderText(children, 'core');
  return Children.map(children, (child, index) => {
    if (typeof child === 'string') return renderText(child, `core-${index}`);
    if (isValidElement(child)) {
      const element = child as ReactElement<{ children?: ReactNode }>;
      if (element.props.children !== undefined) {
        return cloneElement(element, undefined, renderCoreHighlights(element.props.children));
      }
    }
    return child;
  });
}

function parseAiPartOfSpeechDefinitions(markdown: string): { pos: string; meaning: string }[] {
  const firstParagraph = markdown.split(/\n\s*\n/u, 1)[0]?.split(/^#{1,6}\s+/mu, 1)[0] ?? '';
  const matches = firstParagraph.matchAll(/(?:^|[；;，]\s*)(vt|vi|adj|adv|prep|conj|pron|interj|int|aux|art|num|ad|r|a|n|v)\.\s*([^；;\n。]+)/giu);
  const definitions: { pos: string; meaning: string }[] = [];
  const seen = new Set<string>();
  for (const match of matches) {
    const rawPos = match[1].toLowerCase();
    const pos = rawPos === 'a' ? 'adj.' : rawPos === 'ad' || rawPos === 'r' ? 'adv.' : rawPos === 'int' ? 'interj.' : `${rawPos}.`;
    const meaning = match[2].trim().replace(/[，,]+$/u, '');
    const key = `${pos}\u0000${meaning}`;
    if (meaning && !seen.has(key)) {
      seen.add(key);
      definitions.push({ pos, meaning });
    }
  }
  return definitions;
}

const AI_MARKDOWN_COMPONENTS: Components = {
  p: ({ children }) => <p>{renderCoreHighlights(children)}</p>,
  h3: ({ children }) => <h3 className="dictionary-ai-dynamic-heading">{children}</h3>,
  li: ({ children }) => <li>{renderCoreHighlights(children)}</li>,
  strong: ({ children }) => <strong className="dictionary-ai-emphasis">{children}</strong>,
};

function fallbackBriefMeaning(summary: string) {
  const plain = summary.replace(/[*_`]/g, '').replace(/\s+/g, ' ').trim();
  return plain.split(/[。！？;；\n]/u, 1)[0]?.trim() ?? '';
}

function parseEntry(raw: string): DictionaryEntry {
  const jsonStart = raw.indexOf('{');
  const jsonEnd = raw.lastIndexOf('}');
  if (jsonStart < 0 || jsonEnd < jsonStart) throw new Error('词典响应格式不正确，请重试。');
  const value = JSON.parse(raw.slice(jsonStart, jsonEnd + 1)) as Partial<DictionaryEntry> & { brief?: string; brief_meaning?: string; full_translation?: string; translated_text?: string };
  return {
    ...EMPTY_ENTRY,
    ...value,
    shortDef: value.shortDef?.trim() || value.brief?.trim() || value.brief_meaning?.trim() || fallbackBriefMeaning(value.summary ?? ''),
    definitions: Array.isArray(value.definitions) ? value.definitions.filter((item): item is { pos: string; meaning: string } => Boolean(item && typeof item.pos === 'string' && typeof item.meaning === 'string')) : [],
    translation: value.translation?.trim() || value.full_translation?.trim() || value.translated_text?.trim() || '',
    tags: Array.isArray(value.tags) ? value.tags : [],
    context_tips: Array.isArray(value.context_tips) ? value.context_tips : [],
    collocations: Array.isArray(value.collocations) ? value.collocations : [],
    phrases: Array.isArray(value.phrases) ? value.phrases : [],
    synonyms: Array.isArray(value.synonyms) ? value.synonyms : [],
  };
}

export default function DictionaryTranslation({ aiMode, difficulty, motionLevel, loadingStyle, textRevealStyle, model, readingSettings, onToggleSidebar, sidebarCollapsed, isActive }: { aiMode: DictionaryAiMode; difficulty: DictionaryDifficulty; motionLevel: MotionLevel; loadingStyle: LoadingStyle; textRevealStyle: TextRevealStyle; model: string; readingSettings: Pick<TranslationConfig, 'readingEngine' | 'ttsBaseUrl' | 'ttsApiKey' | 'ttsModel' | 'ttsVoiceUs' | 'ttsVoiceUk' | 'ttsAccent' | 'ttsRate' | 'ttsAutoPronounce' | 'ttsHoverPronounce'>; onToggleSidebar: () => void; sidebarCollapsed: boolean; isActive: boolean }) {
  const [query, setQuery] = useState('');
  const [autoPronounceToken, setAutoPronounceToken] = useState(0);
  const [autoPronouncePending, setAutoPronouncePending] = useState(false);
  const [hasSearched, setHasSearched] = useState(false);
  const [initialLayoutReady, setInitialLayoutReady] = useState(false);
  const [greeting, setGreeting] = useState(getTimeGreeting);
  const [recommendedTerms, setRecommendedTerms] = useState(() => chooseRecommendedTerms(difficulty));
  const isComposingRef = useRef(false);
  const [direction, setDirection] = useState('英汉互译');
  const [entry, setEntry] = useState<DictionaryEntry | null>(null);
  const [resultQuery, setResultQuery] = useState('');
  const [resultMode, setResultMode] = useState<'dictionary' | 'sentence' | 'translation' | 'chinese-term' | null>(null);
  const [translationStyle, setTranslationStyle] = useState<TranslationStyle>('general');
  const [translationStyleEpoch, setTranslationStyleEpoch] = useState(0);
  const [translationIndicator, setTranslationIndicator] = useState({ x: 0, width: 0 });
  const translationTabsRef = useRef<HTMLDivElement>(null);
  const [textTranslation, setTextTranslation] = useState('');
  const [textTranslationBusy, setTextTranslationBusy] = useState(false);
  const [textTranslationError, setTextTranslationError] = useState('');
  const [expressionCorrection, setExpressionCorrection] = useState<ExpressionCorrection | null>(null);
  const [correctionCopied, setCorrectionCopied] = useState(false);
  const [sentenceToolPanel, setSentenceToolPanel] = useState<SentenceToolPanel | null>(null);
  const [copiedUpgrade, setCopiedUpgrade] = useState<number | null>(null);
  const [textTranslationRevealEpoch, setTextTranslationRevealEpoch] = useState(0);
  const [sourceCopied, setSourceCopied] = useState(false);
  const [windowPinned, setWindowPinned] = useState(false);
  const [pinBusy, setPinBusy] = useState(false);
  const [tab, setTab] = useState<DictionaryTab>('phrases');
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState('');
  const [localHit, setLocalHit] = useState(false);
  const [explanation, setExplanation] = useState('');
  const [explanationBusy, setExplanationBusy] = useState(false);
  const [explanationCached, setExplanationCached] = useState(false);
  const [explanationError, setExplanationError] = useState('');
  const activeAutoPronounceToken = readingSettings.ttsAutoPronounce && autoPronouncePending ? autoPronounceToken : undefined;
  const requestId = useRef(0);
  const explanationRequestId = useRef(0);
  const explanationStream = useRef({ requestId: 0, raw: '' });
  const textTranslationRequestId = useRef(0);
  const expressionCorrectionRequestId = useRef(0);
  const sentenceToolRequestId = useRef(0);
  const textTranslationCompletedRequestId = useRef<number | null>(null);
  const translationCache = useRef(new Map<string, string>());
  const textareaRef = useRef<HTMLTextAreaElement>(null);
  const dictionaryStageRef = useRef<HTMLDivElement>(null);
  const dictionaryResultsZoneRef = useRef<HTMLDivElement>(null);
  const idleGuideRef = useRef<HTMLDivElement>(null);
  const searchCardRef = useRef<HTMLElement>(null);
  const resultTabs = [
    { id: 'phrases' as const, label: '词组短语', available: (entry?.phrases.length ?? 0) > 0 },
    { id: 'synonyms' as const, label: '同近义词', available: (entry?.synonyms.length ?? 0) > 0 },
    { id: 'etymology' as const, label: '词源', available: Boolean(entry?.etymology.trim()) },
  ].filter((item) => item.available);
  const activeResultTab = resultTabs.some((item) => item.id === tab) ? tab : resultTabs[0]?.id ?? tab;
  const wordForms = entry?.word_forms.split(/[；;]/).map((form) => form.trim()).filter(Boolean) ?? [];
  const sentenceMode = resultMode === 'sentence' || (resultMode === null && isLongTextQuery(resultQuery));
  const translationOnlyMode = resultMode === 'translation';
  const chineseTermMode = resultMode === 'chinese-term';
  const textTranslationMode = sentenceMode || translationOnlyMode;
  const showGrammarTool = sentenceMode && !hasChineseCharacters(resultQuery);
  const showWritingUpgradeTool = sentenceMode || (translationOnlyMode && hasChineseCharacters(resultQuery));
  const composerMode = query.trim()
    ? (isLongTextQuery(query) || isSentenceCandidate(query) ? 'sentence' : 'word')
    : null;
  const sentenceTranslation = entry?.translation?.trim() || entry?.summary?.trim() || '';
  const partOfSpeechDefinitions = entry?.definitions?.length
    ? entry.definitions
    : parseAiPartOfSpeechDefinitions(explanation);
  const difficultyLabel = DIFFICULTY_LABELS[difficulty] ?? DIFFICULTY_LABELS.high;
  const difficultyPresentation = DIFFICULTY_PRESENTATION[difficulty] ?? DIFFICULTY_PRESENTATION.high;

  useEffect(() => {
    const timer = window.setInterval(() => setGreeting(getTimeGreeting()), 60_000);
    return () => window.clearInterval(timer);
  }, []);

  useEffect(() => {
    let secondFrame = 0;
    const firstFrame = window.requestAnimationFrame(() => {
      secondFrame = window.requestAnimationFrame(() => setInitialLayoutReady(true));
    });
    return () => {
      window.cancelAnimationFrame(firstFrame);
      window.cancelAnimationFrame(secondFrame);
    };
  }, []);

  useEffect(() => {
    if (!hasSearched) setRecommendedTerms(chooseRecommendedTerms(difficulty));
  }, [difficulty, hasSearched]);

  useEffect(() => {
    if (!readingSettings.ttsAutoPronounce) setAutoPronouncePending(false);
  }, [readingSettings.ttsAutoPronounce]);

  useEffect(() => {
    let active = true;
    void getCurrentWindow().isAlwaysOnTop().then((pinned) => {
      if (active) setWindowPinned(pinned);
    }).catch(() => {});
    return () => { active = false; };
  }, []);

  useEffect(() => {
    const unlisten = listen<ExplanationChunk>('dictionary://explanation-chunk', ({ payload }) => {
      if (payload.request_id !== explanationRequestId.current || payload.request_id !== explanationStream.current.requestId) return;
      explanationStream.current.raw += payload.text;
      setExplanation(sanitizeExplanationStream(explanationStream.current.raw));
    });
    const unlistenTranslation = listen<ExplanationChunk>('dictionary-text-translation://chunk', ({ payload }) => {
      if (payload.request_id === textTranslationRequestId.current && payload.request_id !== textTranslationCompletedRequestId.current) {
        setTextTranslation((current) => current + payload.text);
      }
    });
    return () => { void unlisten.then((off) => off()); void unlistenTranslation.then((off) => off()); };
  }, []);

  async function toggleWindowPin() {
    if (pinBusy) return;
    const next = !windowPinned;
    setPinBusy(true);
    try {
      await getCurrentWindow().setAlwaysOnTop(next);
      setWindowPinned(next);
    } catch (reason) {
      console.error('切换窗口置顶失败', reason);
    } finally {
      setPinBusy(false);
    }
  }

  useLayoutEffect(() => {
    const textarea = textareaRef.current;
    if (!textarea) return;
    textarea.style.height = 'auto';
    const maxHeight = hasSearched ? (composerMode === 'sentence' ? 200 : 88) : 180;
    const minHeight = hasSearched ? (composerMode === 'sentence' ? 44 : 36) : 30;
    textarea.style.height = `${Math.max(minHeight, Math.min(textarea.scrollHeight, maxHeight))}px`;
    textarea.style.overflowY = textarea.scrollHeight > maxHeight ? 'auto' : 'hidden';
  }, [query, hasSearched, composerMode]);

  useLayoutEffect(() => {
    const stage = dictionaryStageRef.current;
    const guide = idleGuideRef.current;
    const card = searchCardRef.current;
    if (!stage || !guide || !card) return;

    const measure = () => {
      const guideHeight = guide.getBoundingClientRect().height;
      const cardHeight = card.getBoundingClientRect().height;
      const stageHeight = stage.getBoundingClientRect().height;
      stage.style.setProperty('--dictionary-card-height', `${cardHeight}px`);
      stage.style.setProperty('--dictionary-guide-height', `${guideHeight}px`);
      if (stage.classList.contains('is-idle')) {
        const groupHeight = guideHeight + 28 + cardHeight;
        const offset = Math.max(0, (stageHeight - groupHeight) / 2);
        stage.style.setProperty('--dictionary-center-offset', `${offset}px`);
        stage.style.setProperty('--composer-offset', `${offset + guideHeight + 28}px`);
      }
    };

    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(stage);
    observer.observe(guide);
    observer.observe(card);
    return () => observer.disconnect();
  }, []);

  useLayoutEffect(() => {
    const root = document.documentElement;
    if (!isActive) {
      delete root.dataset.dictionaryState;
      return;
    }
    root.dataset.dictionaryState = hasSearched ? 'results' : 'empty';
    return () => {
      if (root.dataset.dictionaryState === (hasSearched ? 'results' : 'empty')) delete root.dataset.dictionaryState;
    };
  }, [hasSearched, isActive]);

  useLayoutEffect(() => {
    const tabs = translationTabsRef.current;
    if (!tabs) return;
    const updateIndicator = () => {
      const active = tabs.querySelector<HTMLElement>('[aria-selected="true"]');
      if (active) setTranslationIndicator({ x: active.offsetLeft, width: active.offsetWidth });
    };
    updateIndicator();
    const observer = new ResizeObserver(updateIndicator);
    observer.observe(tabs);
    return () => observer.disconnect();
  }, [translationStyle]);

  async function explain(text: string, refresh = false) {
    const previousId = explanationRequestId.current;
    const id = ++requestId.current;
    if (previousId > 0) void invoke('cancel_dictionary_explanation', { requestId: previousId }).catch(() => {});
    explanationRequestId.current = id;
    explanationStream.current = { requestId: id, raw: '' };
    setExplanation('');
    setExplanationError('');
    setExplanationCached(false);
    setExplanationBusy(true);
    try {
      const result = await invoke<ExplanationResult>('dictionary_explain', { query: text, requestId: id, refresh });
      if (explanationRequestId.current === id) {
        const cleanedText = sanitizeExplanation(result.text);
        explanationStream.current = { requestId: id, raw: cleanedText };
        setExplanation(cleanedText);
        setExplanationCached(result.cached);
      }
    } catch (reason) {
      if (explanationRequestId.current === id) setExplanationError(String(reason));
    } finally {
      if (explanationRequestId.current === id) setExplanationBusy(false);
    }
  }

  async function translateLongText(text: string, directionValue: string, styleValue: TranslationStyle) {
    const targetLanguage = targetLanguageForTranslation(text, directionValue);
    const cacheStyle = ({ general: 'generic', conversational: 'casual', professional: 'formal', friendly: 'friendly' } as const)[styleValue];
    const cacheKey = JSON.stringify(['sentence-v4', text.trim(), directionValue, targetLanguage, cacheStyle, model.trim()]);
    const previousId = textTranslationRequestId.current;
    const id = previousId + 1;
    textTranslationRequestId.current = id;
    textTranslationCompletedRequestId.current = null;
    if (previousId > 0) void invoke('cancel_dictionary_text_translation', { requestId: previousId }).catch(() => {});

    const cached = translationCache.current.get(cacheKey);
    if (cached !== undefined) {
      textTranslationCompletedRequestId.current = id;
      setTextTranslationRevealEpoch((epoch) => epoch + 1);
      setTextTranslation(cached);
      setTextTranslationError('');
      setTextTranslationBusy(false);
      return;
    }

    setTextTranslationRevealEpoch((epoch) => epoch + 1);
    setTextTranslation('');
    setTextTranslationError('');
    setError('');
    setTextTranslationBusy(true);
    const requestStyle: Record<TranslationStyle, string> = { general: 'generic', conversational: 'casual', professional: 'formal', friendly: 'friendly' };
    try {
      const result = await invoke<string>('translate_dictionary_text', { text: text.trim(), direction: directionValue, style: requestStyle[styleValue], requestId: id });
      if (textTranslationRequestId.current === id) {
        const translated = result.trim();
        textTranslationCompletedRequestId.current = id;
        translationCache.current.set(cacheKey, translated);
        if (translationCache.current.size > 100) translationCache.current.delete(translationCache.current.keys().next().value!);
        setTextTranslation(translated);
      }
    } catch (reason) {
      if (textTranslationRequestId.current === id) setTextTranslationError(String(reason));
    } finally {
      if (textTranslationRequestId.current === id) setTextTranslationBusy(false);
    }
  }

  async function checkEnglishExpression(text: string, id: number) {
    try {
      const result = await invoke<ExpressionCorrection | null>('check_english_expression', { text: text.trim(), requestId: id });
      if (expressionCorrectionRequestId.current === id) {
        setExpressionCorrection(result?.hasError ? result : null);
      }
    } catch {
      if (expressionCorrectionRequestId.current === id) setExpressionCorrection(null);
    }
  }

  async function copyCorrectedExpression() {
    if (!expressionCorrection) return;
    try {
      await navigator.clipboard.writeText(expressionCorrection.corrected);
      setCorrectionCopied(true);
      window.setTimeout(() => setCorrectionCopied(false), 1200);
    } catch {
      setCorrectionCopied(false);
    }
  }

  async function toggleSentenceTool(tool: SentenceToolKind) {
    const activeId = sentenceToolRequestId.current;
    if (sentenceToolPanel?.tool === tool && sentenceToolPanel.status !== 'error') {
      closeSentenceTool();
      return;
    }
    if (sentenceToolPanel?.status === 'loading') {
      void invoke('cancel_sentence_tool', { requestId: activeId }).catch(() => {});
    }
    const id = activeId + 1;
    sentenceToolRequestId.current = id;
    setCopiedUpgrade(null);
    setSentenceToolPanel({ tool, status: 'loading' });
    try {
      const result = await invoke<SentenceToolResult>('run_sentence_tool', { text: resultQuery, tool, requestId: id });
      if (sentenceToolRequestId.current === id) setSentenceToolPanel({ tool, status: 'ready', result });
    } catch (reason) {
      if (sentenceToolRequestId.current === id) setSentenceToolPanel({ tool, status: 'error', error: String(reason) });
    }
  }

  function closeSentenceTool() {
    if (sentenceToolPanel?.status === 'loading') {
      void invoke('cancel_sentence_tool', { requestId: sentenceToolRequestId.current }).catch(() => {});
    }
    sentenceToolRequestId.current += 1;
    setSentenceToolPanel(null);
    setCopiedUpgrade(null);
  }

  async function copyWritingUpgrade(text: string, index: number) {
    try {
      await navigator.clipboard.writeText(text);
      setCopiedUpgrade(index);
      window.setTimeout(() => setCopiedUpgrade((current) => current === index ? null : current), 1200);
    } catch {
      setCopiedUpgrade(null);
    }
  }

  async function search(textValue = query, directionValue = direction) {
    const text = textValue.trim();
    if (!text || busy) return;
    if (readingSettings.ttsAutoPronounce) {
      setAutoPronounceToken((token) => token + 1);
      setAutoPronouncePending(true);
    } else {
      setAutoPronouncePending(false);
    }
    if (dictionaryResultsZoneRef.current) dictionaryResultsZoneRef.current.scrollTop = 0;
    setHasSearched(true);
    setResultQuery(text);
    const hasChineseInput = hasChineseCharacters(text);
    const chineseSentence = hasChineseSentenceSyntax(text);
    const strongSentence = hasSentenceSyntax(text) || chineseSentence;
    const sentenceCandidate = isLongTextQuery(text) || isSentenceCandidate(text);
    const chineseSentenceMode = hasChineseInput && (isLongTextQuery(text) || chineseSentence);
    const chineseTermMode = hasChineseInput && !chineseSentenceMode;
    const previousCorrectionId = expressionCorrectionRequestId.current;
    const correctionId = previousCorrectionId + 1;
    expressionCorrectionRequestId.current = correctionId;
    if (previousCorrectionId > 0) void invoke('cancel_english_expression_check', { requestId: previousCorrectionId }).catch(() => {});
    setExpressionCorrection(null);
    setCorrectionCopied(false);
    const previousToolId = sentenceToolRequestId.current;
    if (previousToolId > 0) void invoke('cancel_sentence_tool', { requestId: previousToolId }).catch(() => {});
    sentenceToolRequestId.current = previousToolId + 1;
    setSentenceToolPanel(null);
    setCopiedUpgrade(null);
    if (!hasChineseInput && sentenceCandidate) void checkEnglishExpression(text, correctionId);
    setResultMode(chineseSentenceMode ? 'translation' : chineseTermMode ? 'chinese-term' : sentenceCandidate ? 'sentence' : 'dictionary');
    setEntry(null);
    const previousLookupId = requestId.current;
    const id = previousLookupId + 1;
    requestId.current = id;
    explanationRequestId.current = id;
    if (previousLookupId > 0) void invoke('cancel_dictionary_explanation', { requestId: previousLookupId }).catch(() => {});
    if (textTranslationRequestId.current > 0) {
      void invoke('cancel_dictionary_text_translation', { requestId: textTranslationRequestId.current }).catch(() => {});
      textTranslationRequestId.current += 1;
    }
    setTextTranslation('');
    setTextTranslationError('');
    setError('');
    if (chineseSentenceMode || isLongTextQuery(text) || chineseSentence) {
      setResultMode(chineseSentenceMode ? 'translation' : 'sentence');
      setEntry(null);
      setLocalHit(false);
      setExplanation('');
      setExplanationBusy(false);
      setExplanationError('');
      setTab('phrases');
      void translateLongText(text, directionValue, translationStyle);
      return;
    }
    if (chineseTermMode) {
      setBusy(true);
      setLocalHit(true);
      setExplanation('');
      setExplanationBusy(false);
      setExplanationError('');
      setTab('phrases');
      try {
        const raw = await invoke<string>('dictionary_lookup', { query: `${directionValue}：${text}`, requestId: id });
        if (requestId.current !== id) return;
        setEntry(parseEntry(raw));
        setBusy(false);
        void explain(text);
      } catch (reason) {
        if (requestId.current === id) setError(String(reason));
      } finally {
        if (requestId.current === id) setBusy(false);
      }
      return;
    }
    setBusy(true);
    setError('');
    setLocalHit(false);
    setExplanation('');
    setExplanationBusy(false);
    setExplanationError('');
    setEntry(null);
    setTab('phrases');
    try {
      const local = await invoke<string | null>('dictionary_lookup_local', { query: `${directionValue}：${text}` });
      if (requestId.current !== id) return;
      if (local && !strongSentence) {
        setResultMode('dictionary');
        setEntry(parseEntry(local));
        setLocalHit(true);
        setBusy(false);
        if (aiMode === 'auto') void explain(text);
        return;
      }
      if (sentenceCandidate) {
        setResultMode('sentence');
        setLocalHit(false);
        setExplanation('');
        setExplanationBusy(false);
        setExplanationError('');
        setBusy(false);
        void translateLongText(text, directionValue, translationStyle);
        return;
      }
      setResultMode('dictionary');
      const raw = await invoke<string>('dictionary_lookup', { query: `${directionValue}：${text}`, requestId: id });
      if (requestId.current === id) setEntry(parseEntry(raw));
    } catch (reason) {
      if (requestId.current === id) setError(String(reason));
    } finally {
      if (requestId.current === id) setBusy(false);
    }
  }

  useEffect(() => {
    if (!isActive) return;
    let disposed = false;
    const openSelection = async () => {
      try {
        const selected = await invoke<string | null>('take_dictionary_selection');
        if (!disposed && selected?.trim()) {
          setQuery(selected);
          void search(selected);
        }
      } catch { /* The dictionary remains usable if there is no pending selection. */ }
    };
    void openSelection();
    const unlisten = listen('minitrans://dictionary-selection-ready', () => { void openSelection(); });
    return () => { disposed = true; void unlisten.then((off) => off()); };
  }, [isActive]);

  function onKeyDown(event: KeyboardEvent<HTMLTextAreaElement>) {
    if (event.key === 'Enter' && !event.shiftKey) {
      event.preventDefault();
      void search();
    }
  }

  function clearSearch() {
    const activeTextRequest = textTranslationRequestId.current;
    const activeRequest = requestId.current;
    const activeCorrectionRequest = expressionCorrectionRequestId.current;
    const activeToolRequest = sentenceToolRequestId.current;
    if (activeTextRequest > 0) void invoke('cancel_dictionary_text_translation', { requestId: activeTextRequest }).catch(() => {});
    if (activeCorrectionRequest > 0) void invoke('cancel_english_expression_check', { requestId: activeCorrectionRequest }).catch(() => {});
    if (activeToolRequest > 0) void invoke('cancel_sentence_tool', { requestId: activeToolRequest }).catch(() => {});
    if (activeRequest > 0) {
      void invoke('cancel_dictionary_explanation', { requestId: activeRequest }).catch(() => {});
      void invoke('cancel_translation', { requestId: activeRequest }).catch(() => {});
    }
    requestId.current += 1;
    explanationRequestId.current += 1;
    textTranslationRequestId.current += 1;
    expressionCorrectionRequestId.current += 1;
    sentenceToolRequestId.current += 1;
    textTranslationCompletedRequestId.current = null;
    explanationStream.current = { requestId: explanationRequestId.current, raw: '' };
    // Commit the empty query and result-state transition together so the fade-out
    // and composer FLIP begin in the same React frame.
    setQuery('');
    setHasSearched(false);
    setResultQuery('');
    setResultMode(null);
    setEntry(null);
    setLocalHit(false);
    setExplanation('');
    setExplanationCached(false);
    setExplanationError('');
    setTextTranslation('');
    setTextTranslationError('');
    setExpressionCorrection(null);
    setCorrectionCopied(false);
    setSentenceToolPanel(null);
    setCopiedUpgrade(null);
    setTextTranslationBusy(false);
    setError('');
    setBusy(false);
    setExplanationBusy(false);
    setAutoPronouncePending(false);
  }

  function handleQueryChange(value: string, isComposing: boolean) {
    setQuery(value);
    if (hasSearched && value.trim() !== resultQuery) setAutoPronouncePending(false);
    if (hasSearched && value.trim() !== resultQuery && sentenceToolPanel) {
      if (sentenceToolPanel.status === 'loading') {
        void invoke('cancel_sentence_tool', { requestId: sentenceToolRequestId.current }).catch(() => {});
      }
      sentenceToolRequestId.current += 1;
      setSentenceToolPanel(null);
      setCopiedUpgrade(null);
    }
    if (hasSearched && value.trim() === '' && !isComposing && !isComposingRef.current) clearSearch();
  }

  const validPhonetic = (value: string | undefined) => {
    const cleaned = value?.trim().replace(/^\/+|\/+$/gu, '') ?? '';
    return cleaned && cleaned !== '—' && cleaned !== '-' ? cleaned : '';
  };
  const ukPhonetic = validPhonetic(entry?.uk_phonetic);
  const usPhonetic = validPhonetic(entry?.us_phonetic);
  const singlePhonetic = validPhonetic(entry?.phonetic);

  return <div className={`dictionary-page ${sentenceMode ? 'dictionary-sentence-mode' : ''} ${hasSearched ? 'dictionary-search-position-top' : 'dictionary-search-position-center'} ${initialLayoutReady ? 'dictionary-layout-ready' : ''}`}>
    <div className="dictionary-heading">
      {sidebarCollapsed && <button type="button" className="sidebar-toggle-button sidebar-toggle-dictionary" aria-label="展开侧边栏" title="展开侧边栏" onClick={onToggleSidebar}><PanelLeftOpen size={18} /></button>}
      <div className="dictionary-title-icon"><BookOpen size={20} /></div>
      <div className="dictionary-heading-copy"><h2>{difficultyLabel}</h2><p>{difficultyPresentation.subtitle}</p></div>
      <button type="button" className={`dictionary-pin-button ${windowPinned ? 'is-pinned' : ''}`} title={windowPinned ? '取消置顶' : '置顶窗口'} aria-label={windowPinned ? '取消置顶' : '置顶窗口'} aria-pressed={windowPinned} disabled={pinBusy} onClick={() => void toggleWindowPin()}>{windowPinned ? <Pin size={16} /> : <PinOff size={16} />}</button>
    </div>
    <div ref={dictionaryStageRef} className={`dictionary-search-stage ${hasSearched ? 'has-results' : 'is-idle'}`}>
    <div ref={idleGuideRef} className={`dictionary-idle-guide ${hasSearched ? 'is-hidden' : 'is-visible'}`} aria-hidden={hasSearched}>
      <div className="dictionary-welcome-art" aria-hidden="true"><span className="dictionary-welcome-card dictionary-welcome-card-latin">A</span><span className="dictionary-welcome-swap">⇄</span><span className="dictionary-welcome-card dictionary-welcome-card-translation">译</span></div>
      <h3>{greeting}</h3>
      <p>查词、理解用法，也把好表达记下来</p>
      <div className="dictionary-recommendations"><span className="dictionary-recommendation-label">试试查</span>{recommendedTerms.map((term) => <button key={term} type="button" onClick={() => { setQuery(term); void search(term); }}>{term}</button>)}<button type="button" className="dictionary-recommendation-refresh" aria-label="换一批推荐词" title="换一批" onClick={() => setRecommendedTerms(chooseRecommendedTerms(difficulty))}><RefreshCw size={13} /></button></div>
    </div>
    <section ref={searchCardRef} className={`dictionary-search-card ${composerMode === 'sentence' ? 'composer-mode-sentence' : ''}`}>
      <div className="dictionary-direction-row"><Select id="dictionary-direction" aria-label="翻译方向" containerClassName="dictionary-direction-select-wrap" className="dictionary-direction-select" value={direction} onChange={(event) => setDirection(event.target.value)}><option>英汉互译</option><option>英译汉</option><option>汉译英</option></Select></div>
      <div className="dictionary-input-row dictionary-textarea-row"><textarea ref={textareaRef} aria-label="输入单词、短语或例句" value={query} onChange={(event) => handleQueryChange(event.target.value, Boolean((event.nativeEvent as InputEvent).isComposing))} onCompositionStart={() => { isComposingRef.current = true; }} onCompositionEnd={(event) => { isComposingRef.current = false; handleQueryChange(event.currentTarget.value, false); }} onKeyDown={onKeyDown} placeholder="输入单词、短语或句子…（Enter 翻译，Shift+Enter 换行）" rows={1} />
        <div className="dictionary-search-actions"><div className="dictionary-source-actions">{sentenceMode && !translationOnlyMode && <ReadAloudButton text={query} settings={readingSettings} className="dictionary-read-aloud dictionary-search-read-aloud" autoPlayToken={textTranslation && !textTranslationBusy ? activeAutoPronounceToken : undefined} onAutoPlay={() => setAutoPronouncePending(false)} />}<Button type="button" variant="ghost" size="icon" title="复制原文" aria-label="复制原文" disabled={!query.trim()} onClick={async () => { try { await navigator.clipboard.writeText(query); setSourceCopied(true); window.setTimeout(() => setSourceCopied(false), 1200); } catch { setTextTranslationError('复制失败，请检查剪贴板权限。'); } }}>{sourceCopied ? <Check size={16} /> : <Copy size={16} />}</Button><Button type="button" variant="ghost" size="icon" title="清空" aria-label="清空" disabled={!query && !hasSearched} onClick={clearSearch}><Eraser size={16} /></Button></div><Button type="button" variant={query.trim() ? 'default' : 'secondary'} className="dictionary-translate-button" disabled={!query.trim() || busy || textTranslationBusy} onClick={() => void search()}>{busy || textTranslationBusy ? <span className="dictionary-search-spinner" /> : null}翻译</Button></div>
      </div>
    </section>

    <div ref={dictionaryResultsZoneRef} className={`dictionary-results-zone ${hasSearched ? 'is-open' : 'is-closed'} ${error || entry || textTranslation || textTranslationError ? 'has-rendered-result' : ''}`} aria-hidden={!hasSearched}>
    {error && <div className="dictionary-error" role="alert">{error}</div>}
    {busy && !textTranslationMode && <section className="dictionary-loading"><span className="dictionary-search-spinner" /><span>{difficultyPresentation.lookupLoading}</span></section>}

    {textTranslationMode && <section key={resultQuery} className={`dictionary-card dictionary-sentence-card ${translationOnlyMode ? 'dictionary-translation-only-card' : ''}`}>
      {!translationOnlyMode && <div ref={translationTabsRef} className="dictionary-translation-tabs" role="tablist" aria-label="译文风格"><span className="dictionary-translation-indicator" aria-hidden="true" style={{ width: `${translationIndicator.width}px`, transform: `translateX(${translationIndicator.x}px)` }} />{TRANSLATION_STYLES.map((style) => <button key={style.id} type="button" role="tab" aria-selected={translationStyle === style.id} className={translationStyle === style.id ? 'active' : ''} onClick={() => { setTranslationStyle(style.id); setTranslationStyleEpoch((epoch) => epoch + 1); if (resultQuery) void translateLongText(resultQuery, direction, style.id); }}>{style.label}</button>)}</div>}
      <div className="dictionary-sentence-output" aria-live="polite" aria-busy={textTranslationBusy || (busy && textTranslationMode)}>{textTranslation ? <div key={translationStyleEpoch} className="translation-output dictionary-sentence-result-enter dictionary-sentence-animated-output"><AnimatedMarkdown key={textTranslationRevealEpoch} text={textTranslation} style={textRevealStyle} motion={motionLevel} /></div> : textTranslationBusy || (busy && textTranslationMode) ? <TranslationLoading style={loadingStyle} /> : textTranslationError ? <p className="dictionary-sentence-error" role="alert">{textTranslationError}</p> : <p className="dictionary-sentence-placeholder">译文会显示在这里</p>}</div>
      {(showGrammarTool || showWritingUpgradeTool) && <div className="dictionary-sentence-tools">
        {showGrammarTool && <Button type="button" variant="secondary" onClick={() => void toggleSentenceTool('grammar')}>{sentenceToolPanel?.tool === 'grammar' ? sentenceToolPanel.status === 'error' ? '重试语法拆解' : '收起语法拆解' : '语法拆解'}</Button>}
        {showWritingUpgradeTool && <Button type="button" variant="secondary" onClick={() => void toggleSentenceTool('upgrade')}>{sentenceToolPanel?.tool === 'upgrade' ? sentenceToolPanel.status === 'error' ? '重试写作升级' : '收起写作升级' : '写作升级'}</Button>}
      </div>}
    </section>}

    {sentenceMode && textTranslation && expressionCorrection?.hasError && <section className="dictionary-card dictionary-correction-card" aria-label="表达纠错">
      <h3 className="dictionary-correction-heading">表达纠错</h3>
      <div className="dictionary-correction-row"><span>原句</span><p>{renderProblematicText(expressionCorrection.original, expressionCorrection.problematicText)}</p></div>
      <div className="dictionary-correction-row"><span>建议改为</span><p>{expressionCorrection.corrected}</p><div className="dictionary-correction-actions"><Button type="button" variant="ghost" size="icon" className="dictionary-correction-copy" title="复制建议句" aria-label="复制建议句" onClick={() => void copyCorrectedExpression()}>{correctionCopied ? <Check size={15} /> : <Copy size={15} />}</Button><ReadAloudButton text={expressionCorrection.corrected} settings={readingSettings} className="dictionary-correction-copy" /></div></div>
      <div className="dictionary-correction-row"><span>说明</span><p>{expressionCorrection.reason}</p></div>
    </section>}

    {sentenceToolPanel && <section className="dictionary-card dictionary-sentence-tool-card" aria-label={sentenceToolPanel.tool === 'grammar' ? '语法拆解' : '写作升级'}>
      <div className="dictionary-sentence-tool-heading"><h3>{sentenceToolPanel.tool === 'grammar' ? '语法拆解' : '写作升级'}</h3><button type="button" onClick={closeSentenceTool}>收起</button></div>
      {sentenceToolPanel.status === 'loading' && <div className="dictionary-sentence-tool-loading"><span className="dictionary-search-spinner" />{sentenceToolPanel.tool === 'grammar' ? '正在拆解句子结构…' : '正在整理升级表达…'}</div>}
      {sentenceToolPanel.status === 'error' && <div className="dictionary-sentence-tool-error"><p>{sentenceToolPanel.error}</p><Button type="button" variant="secondary" onClick={() => void toggleSentenceTool(sentenceToolPanel.tool)}>重试</Button></div>}
      {sentenceToolPanel.status === 'ready' && sentenceToolPanel.tool === 'grammar' && sentenceToolPanel.result.markdown && <ReactMarkdown className="dictionary-ai-markdown" components={AI_MARKDOWN_COMPONENTS}>{sentenceToolPanel.result.markdown}</ReactMarkdown>}
      {sentenceToolPanel.status === 'ready' && sentenceToolPanel.tool === 'upgrade' && <div className="dictionary-upgrade-versions">{sentenceToolPanel.result.versions.map((version, index) => <article className="dictionary-upgrade-version" key={`${version.label}-${index}`}><div className="dictionary-upgrade-version-heading"><h4>{version.label}</h4><Button type="button" variant="ghost" size="icon" className="dictionary-correction-copy" title={`复制${version.label}`} aria-label={`复制${version.label}`} onClick={() => void copyWritingUpgrade(version.text, index)}>{copiedUpgrade === index ? <Check size={15} /> : <Copy size={15} />}</Button></div><p className="dictionary-upgrade-text">{version.text}</p><p className="dictionary-upgrade-explanation">{version.explanation}</p></article>)}</div>}
    </section>}

    {entry && <div className="dictionary-result-scroll">
      <section key={`${resultQuery}-${entry.word}`} className="dictionary-card dictionary-word-card">
        <div className="dictionary-word-top"><h3>{sentenceMode ? resultQuery : entry.word || query.trim()}</h3>{!sentenceMode && <ReadAloudButton text={entry.word || query.trim()} settings={readingSettings} className="dictionary-word-read-aloud" autoPlayToken={activeAutoPronounceToken} onAutoPlay={() => setAutoPronouncePending(false)} />}{chineseTermMode && <small className="dictionary-source-label">中文：{resultQuery}</small>}{sentenceMode ? (sentenceTranslation && <p className="dictionary-sentence-translation">{sentenceTranslation}</p>) : (!partOfSpeechDefinitions.length && entry.shortDef && <span className="dictionary-brief-meaning" title={entry.shortDef}>{entry.shortDef}</span>)}{!sentenceMode && (!chineseTermMode || !/\s/u.test(entry.word.trim())) && ((ukPhonetic && usPhonetic) || singlePhonetic) && <div className="dictionary-phonetics">{ukPhonetic && usPhonetic ? <><span>英 <b>/{ukPhonetic}/</b></span><span>美 <b>/{usPhonetic}/</b></span></> : <span className="dictionary-single-phonetic">/{singlePhonetic}/</span>}</div>}</div>
        {!sentenceMode && partOfSpeechDefinitions.length > 0 && <div className="dictionary-pos-definitions" aria-label="按词性简明释义">{partOfSpeechDefinitions.map((item, index) => <div className="dictionary-pos-definition" key={`${item.pos}-${index}`}><span className="dictionary-pos-label">{item.pos}</span><span className="dictionary-pos-meaning">{item.meaning}</span></div>)}</div>}
        {!sentenceMode && (!chineseTermMode || !/\s/u.test(entry.word.trim())) && wordForms.length > 0 && <div className="dictionary-forms">{wordForms.map((item, index) => { const separator = item.indexOf(' '); const label = separator < 0 ? item : item.slice(0, separator); const form = separator < 0 ? '' : item.slice(separator + 1); return <span className="dictionary-form-item" key={`${index}-${item}`}><span className="dictionary-form-label">{label}</span>{form && <strong>{form}</strong>}</span>; })}</div>}
      </section>

      <section key={`${resultQuery}-${entry.word}-explanation`} className={`dictionary-card dictionary-explanation-card dictionary-ai-mode-${difficulty}`}>
        <div className="dictionary-ai-heading"><div><h3 className="dictionary-section-heading">{localHit ? 'AI 深度讲解' : '核心释义'}</h3>{localHit && <small className="dictionary-ai-subtitle">{difficultyPresentation.subtitle}</small>}</div>{localHit && <div className="dictionary-ai-actions">{explanationCached && <small>缓存命中</small>}{!explanationBusy && <Button type="button" variant="secondary" onClick={() => void explain(chineseTermMode ? resultQuery : entry.word || query.trim(), Boolean(explanation))}><Sparkles size={14} />{explanation ? '重新讲解' : 'AI 讲解'}</Button>}</div>}</div>
        {localHit ? <>{explanationBusy && !explanation && <p className="dictionary-ai-state">{difficultyPresentation.loading}</p>}{explanation && <ReactMarkdown className="dictionary-ai-markdown" components={AI_MARKDOWN_COMPONENTS}>{stableCoreHighlights(sanitizeExplanation(explanation).replace(/^(#{3}\s*)[•·]\s*/gmu, '$1'), explanationBusy)}</ReactMarkdown>}{explanationError && <p className="dictionary-error">{explanationError}</p>}</> : <>
        {entry.summary_highlight && <p className="dictionary-highlight"><strong className="dictionary-highlight-label">{difficultyPresentation.highlight}</strong>{entry.summary_highlight}</p>}
        {!sentenceMode && entry.summary && entry.summary !== entry.summary_highlight && <p className="dictionary-summary">{entry.summary}</p>}
        {!!entry.context_tips.length && <div className="dictionary-tip-group"><h4>怎么根据语境判断</h4><ul>{entry.context_tips.slice(0, 4).map((tip, index) => <li key={`${index}-${tip}`}>{tip}</li>)}</ul></div>}
        {!!entry.collocations.length && <div className="dictionary-tip-group dictionary-collocation-group"><h4>常见搭配和词形</h4><ul>{entry.collocations.slice(0, 5).map((item, index) => <li key={`${index}-${item.phrase}`}><strong>{item.phrase}</strong><span>{item.note}</span></li>)}</ul></div>}
        </>}
      </section>

      {resultTabs.length > 0 && <section className="dictionary-card dictionary-tabs-card">
        <div className="dictionary-tabs" role="tablist" aria-label="扩展词典信息">{resultTabs.map((item) => <button key={item.id} id={`dictionary-tab-${item.id}`} type="button" role="tab" aria-selected={activeResultTab === item.id} aria-controls="dictionary-tab-panel" className={activeResultTab === item.id ? 'active' : ''} onClick={() => setTab(item.id)}>{item.label}</button>)}</div>
        <div id="dictionary-tab-panel" className="dictionary-tab-panel" role="tabpanel" aria-labelledby={`dictionary-tab-${activeResultTab}`}>
          {activeResultTab === 'phrases' && <ol className="dictionary-phrase-list">{entry.phrases.map((item, index) => <li key={`${index}-${item.en}`}><strong>{item.en}</strong><span>{item.zh}</span></li>)}</ol>}
          {activeResultTab === 'synonyms' && <ul className="dictionary-synonym-list">{entry.synonyms.map((item, index) => <li key={`${index}-${item.word}`}><strong>{item.word}</strong><small>{item.pos}</small><span>{item.meaning}</span></li>)}</ul>}
          {activeResultTab === 'etymology' && <p className="dictionary-etymology">{entry.etymology}</p>}
        </div>
      </section>}
    </div>}
    </div>
    </div>
  </div>;
}



