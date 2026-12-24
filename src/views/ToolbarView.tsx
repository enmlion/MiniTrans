import { useCallback, useEffect, useRef, useState, type PointerEvent, type ReactNode } from 'react';
import { Check, Copy, Languages, Maximize2 } from 'lucide-react';
import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { Button } from '../components/ui/button';

interface ToolbarViewProps {
  onTranslate: () => void;
  onExpand: () => void;
}

type ToolbarAction = 'translate' | 'copy' | 'expand';

export default function ToolbarView({ onTranslate, onExpand }: ToolbarViewProps) {
  const [copied, setCopied] = useState(false);
  const [tooltip, setTooltip] = useState<ToolbarAction | null>(null);
  const hoverTimer = useRef<number | null>(null);
  const hoverAction = useRef<ToolbarAction | null>(null);
  const dismissTooltip = useCallback(() => {
    if (hoverTimer.current !== null) window.clearTimeout(hoverTimer.current);
    hoverTimer.current = null;
    hoverAction.current = null;
    setTooltip(null);
  }, []);

  useEffect(() => {
    const reset = () => {
      dismissTooltip();
      const focused = document.activeElement;
      if (focused instanceof HTMLButtonElement && focused.closest('.toolbar-window')) focused.blur();
    };
    const subscription = listen('minitrans://toolbar-selection', reset).catch((error) => {
      console.error('无法监听划词工具栏重置事件', error);
    });
    window.addEventListener('blur', reset);
    window.addEventListener('focus', reset);
    document.addEventListener('visibilitychange', reset);
    return () => {
      window.removeEventListener('blur', reset);
      window.removeEventListener('focus', reset);
      document.removeEventListener('visibilitychange', reset);
      void subscription.then((unlisten) => unlisten?.());
      if (hoverTimer.current !== null) window.clearTimeout(hoverTimer.current);
    };
  }, [dismissTooltip]);

  const scheduleTooltip = (action: ToolbarAction, event: PointerEvent<HTMLButtonElement>) => {
    // Showing an existing webview can leave the pointer over a button from a prior selection.
    if (event.pointerType !== 'mouse' || (!event.movementX && !event.movementY) || hoverAction.current === action) return;
    dismissTooltip();
    hoverAction.current = action;
    hoverTimer.current = window.setTimeout(() => {
      hoverTimer.current = null;
      setTooltip(action);
    }, 300);
  };

  const copySelection = async () => {
    try {
      const currentSelection = await invoke<string | null>('get_toolbar_selection');
      if (!currentSelection?.trim()) return;
      await navigator.clipboard.writeText(currentSelection);
      setCopied(true);
      window.setTimeout(() => setCopied(false), 1200);
    } catch { setCopied(false); }
  };

  const renderAction = (action: ToolbarAction, label: string, className: string, run: () => void, content: ReactNode) => {
    const tooltipId = `toolbar-${action}-tooltip`;
    return <span className={`toolbar-button-wrap toolbar-button-wrap-${action}`}>
      <Button
        variant="ghost"
        size={action === 'expand' ? 'icon' : 'default'}
        className={className}
        aria-label={label}
        aria-describedby={tooltip === action ? tooltipId : undefined}
        onPointerMove={(event) => scheduleTooltip(action, event)}
        onPointerLeave={dismissTooltip}
        onPointerCancel={dismissTooltip}
        onPointerDown={dismissTooltip}
        onClick={(event) => {
          event.currentTarget.blur();
          dismissTooltip();
          run();
        }}
      >{content}</Button>
      {tooltip === action && <span id={tooltipId} className="toolbar-tooltip" role="tooltip">{label}</span>}
    </span>;
  };

  return <div className="toolbar-window toolbar-actions">
    {renderAction('translate', '翻译选中文本', 'toolbar-action toolbar-translate', onTranslate, <><Languages size={16} strokeWidth={1.75} />翻译</>)}
    {renderAction('copy', '复制选中文本', `toolbar-action toolbar-copy${copied ? ' is-copied' : ''}`, () => void copySelection(), <>
      {copied ? <Check size={16} strokeWidth={1.75} /> : <Copy size={16} strokeWidth={1.75} />}
      {copied ? '已复制' : '复制'}
    </>)}
    <span className="toolbar-divider" aria-hidden="true" />
    {renderAction('expand', '在主窗口展开', 'toolbar-expand', onExpand, <Maximize2 size={16} strokeWidth={1.75} />)}
  </div>;
}
