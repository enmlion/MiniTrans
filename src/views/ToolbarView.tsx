import { useEffect, useState } from 'react';
import { Check, Copy, Languages, Maximize2 } from 'lucide-react';
import { invoke } from '@tauri-apps/api/core';
import { Button } from '../components/ui/button';

interface ToolbarViewProps {
  onTranslate: () => void;
  onExpand: (selection: string) => void;
}

export default function ToolbarView({ onTranslate, onExpand }: ToolbarViewProps) {
  const [selection, setSelection] = useState('');
  const [copied, setCopied] = useState(false);
  useEffect(() => {
    let active = true;
    void invoke<string | null>('get_toolbar_selection').then((text) => {
      if (active && text) setSelection(text);
    }).catch(() => {});
    return () => { active = false; };
  }, []);
  const copySelection = async () => {
    if (!selection) return;
    try {
      await navigator.clipboard.writeText(selection);
      setCopied(true);
      window.setTimeout(() => setCopied(false), 1500);
    } catch { setCopied(false); }
  };
  return <div className="toolbar-window toolbar-actions">
    <Button variant="ghost" className="toolbar-action" title="翻译选中文本" aria-label="翻译选中文本" onClick={onTranslate}><Languages size={16} />翻译</Button>
    <Button variant="ghost" className="toolbar-action" title="复制选中文本" aria-label="复制选中文本" onClick={() => void copySelection()}>{copied ? <Check size={16} /> : <Copy size={16} />}{copied ? '已复制' : '复制'}</Button>
    <Button variant="ghost" size="icon" className="toolbar-expand" title="在主窗口展开" aria-label="在主窗口展开" onClick={() => onExpand(selection)}><Maximize2 size={16} /></Button>
  </div>;
}
