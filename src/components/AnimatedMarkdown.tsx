import { Children, cloneElement, isValidElement, useEffect, useMemo, useRef, useState, type ReactNode } from 'react';
import ReactMarkdown, { type Components } from 'react-markdown';
import type { Pluggable, PluggableList } from 'unified';
import type { TextRevealStyle, MotionLevel } from '../types';

type HastNode = {
  type: string;
  value?: string;
  tagName?: string;
  properties?: Record<string, unknown>;
  children?: HastNode[];
};

function collectText(node: HastNode): string {
  if (node.type === 'text') return node.value ?? '';
  return (node.children ?? []).map(collectText).join('');
}

function makeRevealPlugin(previousText: React.MutableRefObject<string>): Pluggable {
  return function revealNewText() {
    return (tree: unknown) => {
      const root = tree as HastNode;
      const current = collectText(root);
      const previous = previousText.current;
      let sharedPrefix = 0;
      while (sharedPrefix < previous.length && sharedPrefix < current.length && previous[sharedPrefix] === current[sharedPrefix]) sharedPrefix += 1;

      let offset = 0;
      const markNewText = (parent: HastNode) => {
        const children = parent.children;
        if (!children) return;
        const next: HastNode[] = [];
        for (const child of children) {
          if (child.type === 'text') {
            const value = child.value ?? '';
            const start = offset;
            const end = start + value.length;
            offset = end;
            if (end <= sharedPrefix || value.length === 0) {
              next.push(child);
              continue;
            }
            const prefixLength = Math.max(0, sharedPrefix - start);
            if (prefixLength > 0) next.push({ ...child, value: value.slice(0, prefixLength) });
            next.push({
              type: 'element',
              tagName: 'span',
              properties: { className: ['text-reveal-new'] },
              children: [{ type: 'text', value: value.slice(prefixLength) }],
            });
          } else {
            markNewText(child);
            next.push(child);
          }
        }
        parent.children = next;
      };
      markNewText(root);
      previousText.current = current;
    };
  } as Pluggable;
}

export function ScrambledText({ text, motion }: { text: string; motion: MotionLevel }) {
  const [display, setDisplay] = useState(text);
  const elementRef = useRef<HTMLSpanElement>(null);
  useEffect(() => {
    if (motion === 'off' || text.length === 0) {
      setDisplay(text);
      return;
    }
    const context = document.createElement('canvas').getContext('2d');
    if (context && elementRef.current) context.font = getComputedStyle(elementRef.current).font;
    const glyphs = Array.from('ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789');
    const widths = new Map(glyphs.map((glyph) => [glyph, context?.measureText(glyph).width ?? 0]));
    const originalGlyphs = Array.from(text);
    const scramble = (character: string) => {
      if (!/^[A-Za-z0-9]$/.test(character) || !context) return character;
      const width = context.measureText(character).width;
      const matches = glyphs.filter((glyph) => glyph !== character && Math.abs((widths.get(glyph) ?? Infinity) - width) <= 0.15);
      return matches.length ? matches[Math.floor(Math.random() * matches.length)] : character;
    };
    const duration = motion === 'high' ? 550 : motion === 'low' ? 380 : 480;
    const frameInterval = motion === 'high' ? 60 : motion === 'low' ? 45 : 50;
    const started = performance.now();
    const timer = window.setInterval(() => {
      const elapsed = performance.now() - started;
      if (elapsed >= duration) {
        setDisplay(text);
        window.clearInterval(timer);
        return;
      }
      const settled = Math.floor((elapsed / duration) * originalGlyphs.length);
      setDisplay(originalGlyphs.map((character, index) => index < settled ? character : scramble(character)).join(''));
    }, frameInterval);
    return () => window.clearInterval(timer);
  }, [text, motion]);
  return <span ref={elementRef} className="text-reveal-new text-reveal-scramble">{display}</span>;
}

function renderCoreHighlights(children: ReactNode): ReactNode {
  return Children.map(children, (child) => {
    if (typeof child === 'string') {
      const matches = [...child.matchAll(/==([\s\S]+?)==/gu)];
      if (matches.length === 0) return child;
      const nodes: ReactNode[] = [];
      let cursor = 0;
      for (const match of matches) {
        const index = match.index ?? 0;
        if (index > cursor) nodes.push(child.slice(cursor, index));
        nodes.push(<mark className="dictionary-core-highlight" key={`core-${index}`}>{match[1]}</mark>);
        cursor = index + match[0].length;
      }
      if (cursor < child.length) nodes.push(child.slice(cursor));
      return nodes;
    }
    if (isValidElement<{ children?: ReactNode }>(child)) {
      return cloneElement(child, undefined, renderCoreHighlights(child.props.children));
    }
    return child;
  });
}

export default function AnimatedMarkdown({ text, style, motion, highlightCore = false }: { text: string; style: TextRevealStyle; motion: MotionLevel; highlightCore?: boolean }) {
  const previousText = useRef('');
  const rehypePlugins = useMemo<PluggableList>(() => [makeRevealPlugin(previousText)], []);
  const components = useMemo<Components>(() => ({
    strong: ({ children }: { children?: React.ReactNode }) => <strong className="font-semibold">{children}</strong>,
    ul: ({ children }: { children?: React.ReactNode }) => <ul className="list-disc pl-4 my-2 space-y-1">{children}</ul>,
    li: ({ children }: { children?: React.ReactNode }) => <li className="pl-0.5">{children}</li>,
    p: ({ children }: { children?: React.ReactNode }) => <p className="my-2 first:mt-0 last:mb-0">{highlightCore ? renderCoreHighlights(children) : children}</p>,
    ol: ({ children }: { children?: React.ReactNode }) => <ol className="list-decimal pl-4 my-2 space-y-1">{children}</ol>,
    span: ({ children, className, node: _node, ...props }) => {
      if (className?.split(' ').includes('text-reveal-new')) {
        if (style === 'scramble' && typeof children === 'string') return <ScrambledText text={children} motion={motion} />;
        return <span {...props} className={`text-reveal-new text-reveal-${style}`}>{children}</span>;
      }
      return <span {...props} className={className}>{children}</span>;
    },
  }), [style, motion, highlightCore]);

  return <ReactMarkdown skipHtml rehypePlugins={rehypePlugins} components={components}>{text}</ReactMarkdown>;
}
