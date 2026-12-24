import { useState } from 'react';
import { Check, Copy, Languages, Maximize2 } from 'lucide-react';
import { invoke } from '@tauri-apps/api/core';
import { Button } from '../components/ui/button';

interface ToolbarViewProps {
  onTranslate: () => void;
  onExpand: () => void;
}

export default function ToolbarView({ onTranslate, onExpand }: ToolbarViewProps) {
  const [copied, setCopied] = useState(false);
  const copySelection = async () => {
    try {
      const currentSelection = await invoke<string | null>('get_toolbar_selection');
      if (!currentSelection?.trim()) return;
      await navigator.clipboard.writeText(currentSelection);
      setCopied(true);
      window.setTimeout(() => setCopied(false), 1200);
    } catch { setCopied(false); }
  };
  return <div className="toolbar-window toolbar-actions">
    <Button variant="ghost" className="toolbar-action toolbar-translate" title="翻译选中文本" aria-label="翻译选中文本" onClick={onTranslate}><Languages size={16} strokeWidth={1.75} />翻译</Button>
    <Button variant="ghost" className={`toolbar-action toolbar-copy${copied ? ' is-copied' : ''}`} title="复制选中文本" aria-label="复制选中文本" onClick={() => void copySelection()}>{copied ? <Check size={16} strokeWidth={1.75} /> : <Copy size={16} strokeWidth={1.75} />}{copied ? '已复制' : '复制'}</Button>
    <span className="toolbar-divider" aria-hidden="true" />
    <span className="toolbar-expand-wrap">
      <Button variant="ghost" size="icon" className="toolbar-expand" title="" aria-label="在主窗口展开" aria-describedby="toolbar-expand-tooltip" onClick={onExpand}><Maximize2 size={16} strokeWidth={1.75} /></Button>
      <span id="toolbar-expand-tooltip" className="toolbar-tooltip" role="tooltip">在主窗口展开</span>
    </span>
  </div>;
}
