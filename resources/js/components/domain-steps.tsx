import { Check } from 'lucide-react';

import { cn } from '@/lib/utils';

const STEPS = ['Domain', 'DNS records', 'Verify', 'First mailbox'] as const;

/** The add-domain wizard's progress (AddDomain.dc.html). `current` is 1-based. */
export function DomainSteps({ current }: { current: number }) {
    return (
        <ol aria-label="Steps" className="flex flex-wrap gap-x-7 gap-y-2">
            {STEPS.map((label, index) => {
                const step = index + 1;
                const done = step < current;
                const isCurrent = step === current;

                return (
                    <li
                        key={label}
                        aria-current={isCurrent ? 'step' : undefined}
                        className={cn(
                            'flex items-center gap-2 text-[13px]',
                            isCurrent
                                ? 'font-medium text-foreground'
                                : done
                                  ? 'text-foreground'
                                  : 'text-muted-foreground',
                        )}
                    >
                        <span
                            className={cn(
                                'flex size-[22px] items-center justify-center rounded-full border font-mono text-xs font-medium',
                                done && 'border-foreground bg-foreground text-background',
                                isCurrent && 'border-foreground',
                                !done && !isCurrent && 'border-input',
                            )}
                        >
                            {done ? <Check className="size-3" strokeWidth={3} aria-hidden /> : step}
                        </span>
                        {label}
                    </li>
                );
            })}
        </ol>
    );
}
