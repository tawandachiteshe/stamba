import { Check, TriangleAlert, X } from 'lucide-react';
import type { ReactNode } from 'react';

import { cn } from '@/lib/utils';

export type Tone = 'ok' | 'warn' | 'bad' | 'neutral';

const TONES: Record<Tone, string> = {
    ok: 'bg-success-bg text-success',
    warn: 'bg-warning-bg text-warning',
    bad: 'bg-danger-bg text-danger',
    neutral: 'bg-muted text-muted-foreground',
};

const TEXT: Record<Tone, string> = {
    ok: 'text-success',
    warn: 'text-warning',
    bad: 'text-danger',
    neutral: 'text-muted-foreground',
};

/** Each state has its own shape, so it reads without colour (Direction.dc.html). */
function Shape({ tone, className }: { tone: Tone; className?: string }) {
    const props = { className: cn('size-[11px] shrink-0', className), strokeWidth: 3, 'aria-hidden': true } as const;
    switch (tone) {
        case 'ok':
            return <Check {...props} />;
        case 'warn':
            return <TriangleAlert {...props} strokeWidth={2.5} />;
        case 'bad':
            return <X {...props} />;
        case 'neutral':
            return null;
    }
}

export function StatusPill({ tone, children, className }: { tone: Tone; children: ReactNode; className?: string }) {
    return (
        <span
            className={cn(
                'inline-flex h-[22px] items-center gap-1 rounded-sm px-2 text-xs font-medium whitespace-nowrap',
                TONES[tone],
                className,
            )}
        >
            <Shape tone={tone} />
            {children}
        </span>
    );
}

/** The shape and a short word, without a filled background: for the status column of a table. */
export function StatusMark({ tone, children }: { tone: Tone; children: ReactNode }) {
    return (
        <span className={cn('inline-flex items-center gap-1.5 text-[13px] font-medium whitespace-nowrap', TEXT[tone])}>
            <Shape tone={tone} className="size-3" />
            {children}
        </span>
    );
}
