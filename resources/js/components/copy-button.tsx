import { Check, Copy } from 'lucide-react';
import { useState } from 'react';

import { Button } from '@/components/ui/button';
import { cn } from '@/lib/utils';

interface Props {
    text: string;
    /** Visible label; without one the button is a small icon, and `accessibleName` names it. */
    label?: string;
    accessibleName?: string;
    className?: string;
}

export function CopyButton({ text, label, accessibleName, className }: Props) {
    const [copied, setCopied] = useState(false);

    async function copy() {
        await navigator.clipboard.writeText(text);
        setCopied(true);
        setTimeout(() => setCopied(false), 2000);
    }

    const Icon = copied ? Check : Copy;

    if (!label) {
        return (
            <Button
                type="button"
                variant="ghost"
                size="icon-sm"
                className={cn('size-7 text-muted-foreground hover:text-foreground', className)}
                aria-label={copied ? 'Copied' : (accessibleName ?? 'Copy')}
                title={copied ? 'Copied' : (accessibleName ?? 'Copy')}
                onClick={() => void copy()}
            >
                <Icon className="size-3.5" aria-hidden />
            </Button>
        );
    }

    return (
        <Button
            type="button"
            variant="outline"
            size="sm"
            className={cn('self-start', className)}
            aria-label={accessibleName}
            onClick={() => void copy()}
        >
            <Icon className="size-[13px]" aria-hidden />
            {copied ? 'Copied' : label}
        </Button>
    );
}
