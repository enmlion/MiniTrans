import type { LoadingStyle } from '../types';

const GLYPHS = ['文', 'A', 'あ', '한', 'α'] as const;

function Dots() {
  return <span className="translation-loading-dots" aria-hidden="true"><i /><i /><i /></span>;
}

function Skeleton() {
  return <span className="translation-loading-skeleton" aria-hidden="true"><i /><i /></span>;
}

export default function TranslationLoading({ style }: { style?: LoadingStyle } = {}) {
  return <div className="translation-loading" data-loading-style={style} role="status" aria-live="polite" aria-label="正在翻译">
    <span className="translation-loading-static">正在翻译…</span>
    <div className="translation-loading-variant decode-loading" aria-hidden="true">
      <div className="translation-loading-line"><span className="translation-loading-glyph">{GLYPHS.map((glyph) => <i key={glyph}>{glyph}</i>)}</span><span className="translation-loading-copy">正在翻译…<Dots /></span></div>
      <Skeleton />
    </div>
    <div className="translation-loading-variant glide-loading" aria-hidden="true">
      <div className="translation-loading-line"><span className="glide-trail"><i /><i /><i /><svg viewBox="0 0 24 24"><path d="M3 11.5 21 3l-6.8 18-3.1-7.1L3 11.5Z" /><path d="m11.1 13.9 4.8-5" /></svg></span><span className="translation-loading-copy">正在翻译…</span></div>
    </div>
    <div className="translation-loading-variant shimmer-loading" aria-hidden="true"><span className="translation-loading-copy">正在翻译…</span><Skeleton /></div>
    <div className="translation-loading-variant dots-loading" aria-hidden="true"><span className="dots-bubble"><Dots /></span><span className="translation-loading-copy">正在翻译…</span></div>
  </div>;
}
