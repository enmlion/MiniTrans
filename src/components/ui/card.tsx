import * as React from 'react';
import { cn } from '../../lib/utils';

export const Card = React.forwardRef<HTMLElement, React.HTMLAttributes<HTMLElement>>(({ className, ...props }, ref) => (
  <section ref={ref} className={cn('rounded-xl border border-black/[0.06] bg-white text-[#1D1D1F] shadow-[0_1px_2px_rgba(0,0,0,0.03)]', className)} {...props} />
));
Card.displayName = 'Card';

export function CardHeader({ className, ...props }: React.HTMLAttributes<HTMLDivElement>) {
  return <div className={cn('px-4 pb-2 pt-3.5 text-[13px] font-semibold', className)} {...props} />;
}

export function CardContent({ className, ...props }: React.HTMLAttributes<HTMLDivElement>) {
  return <div className={cn('p-0', className)} {...props} />;
}

