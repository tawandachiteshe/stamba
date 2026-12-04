import { Check, Clock, X } from 'lucide-react';
import type { ReactNode } from 'react';

import { cn } from '@/lib/utils';

export type Tone = 'ok' | 'warn' | 'bad' | 'neutral';

const TONES: Record<Tone, string> = {
    ok: 'bg-success-bg text-success',
    warn: 'bg-warning-bg text-warning',
    bad: 'bg-danger-bg text-danger',
    neutral: 'bg-muted text-muted-foreground',
};

const ICONS: Record<Tone, ReactNode> = {
    ok: <Check className="size-[11px]" strokeWidth={3} aria-hidden />,
    warn: <Clock className="size-[11px]" strokeWidth={3} aria-hidden />,
    bad: <X className="size-[11px]" strokeWidth={3} aria-hidden />,
    neutral: null,
};

export function StatusPill({ tone, children, className }: { tone: Tone; children: ReactNode; className?: string }) {
    return (
        <span
            className={cn(
                'inline-flex h-[22px] items-center gap-1 rounded-sm px-2 text-xs font-medium whitespace-nowrap',
                TONES[tone],
                className,
            )}
        >
            {ICONS[tone]}
            {children}
        </span>
    );
}
