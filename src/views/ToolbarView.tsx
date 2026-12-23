import { Languages } from 'lucide-react';
import { Button } from '../components/ui/button';

interface ToolbarViewProps {
  onTranslate: () => void;
}

export default function ToolbarView({ onTranslate }: ToolbarViewProps) {
  return <Button variant="outline" className="toolbar-window" onClick={onTranslate}>
    <Languages size={17} aria-hidden="true" /> 翻译
  </Button>;
}
