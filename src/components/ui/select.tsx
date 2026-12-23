import * as React from 'react';
import { ChevronDown } from 'lucide-react';
import { cn } from '../../lib/utils';

export interface SelectProps extends React.SelectHTMLAttributes<HTMLSelectElement> {
  containerClassName?: string;
}

export const Select = React.forwardRef<HTMLSelectElement, SelectProps>(({ className, containerClassName, children, ...props }, ref) => (
  <div className={cn('relative inline-flex min-w-0 items-center', containerClassName)}>
    <select ref={ref} className={cn('flex h-8 w-full min-w-0 appearance-none rounded-md border border-black/10 bg-white py-1 pl-3 pr-8 text-[13px] text-[#1D1D1F] outline-none transition-all duration-150 focus-visible:border-[#007AFF] focus-visible:ring-2 focus-visible:ring-[#007AFF]/20 disabled:cursor-not-allowed disabled:opacity-50', className)} {...props}>{children}</select>
    <ChevronDown aria-hidden="true" className="pointer-events-none absolute right-2.5 top-1/2 h-3.5 w-3.5 -translate-y-1/2 text-[#86868B]" />
  </div>
));
Select.displayName = 'Select';

