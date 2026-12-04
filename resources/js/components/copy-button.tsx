import { Copy } from 'lucide-react';
import { useState } from 'react';

import { Button } from '@/components/ui/button';
import { cn } from '@/lib/utils';

interface Props {
    text: string;
    label: string;
    /** Screen-reader name when several Copy buttons sit on one page. */
    accessibleName?: string;
    icon?: boolean;
    className?: string;
}

export function CopyButton({ text, label, accessibleName, icon = false, className }: Props) {
    const [copied, setCopied] = useState(false);

    async function copy() {
        await navigator.clipboard.writeText(text);
        setCopied(true);
        setTimeout(() => setCopied(false), 2000);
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
            {icon && <Copy className="size-[13px]" aria-hidden />}
            {copied ? 'Copied' : label}
        </Button>
    );
}
