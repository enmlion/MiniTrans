import * as React from 'react';
import { cn } from '../../lib/utils';

export interface SwitchProps extends Omit<React.ButtonHTMLAttributes<HTMLButtonElement>, 'onChange'> {
  checked?: boolean;
  onCheckedChange?: (checked: boolean) => void;
}

export const Switch = React.forwardRef<HTMLButtonElement, SwitchProps>(({ checked = false, onCheckedChange, className, disabled, ...props }, ref) => (
  <button ref={ref} type="button" role="switch" aria-checked={checked} disabled={disabled} onClick={() => onCheckedChange?.(!checked)} className={cn('relative inline-flex h-[22px] w-[38px] shrink-0 items-center rounded-full bg-[#E5E5EA] p-[2px] transition-all duration-200 ease-[cubic-bezier(.25,.1,.25,1)] focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[#007AFF]/30 disabled:cursor-not-allowed disabled:opacity-50 data-[state=checked]:bg-[#34C759]', className)} data-state={checked ? 'checked' : 'unchecked'} {...props}>
    <span className={cn('pointer-events-none block h-[18px] w-[18px] rounded-full bg-white shadow-[0_1px_3px_rgba(0,0,0,.22)] transition-transform duration-200 ease-[cubic-bezier(.25,.1,.25,1)]', checked && 'translate-x-4')} />
  </button>
));
Switch.displayName = 'Switch';

