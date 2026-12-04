import { X } from 'lucide-react';
import { useId } from 'react';

import { FieldError } from '@/components/field-error';
import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';

/** `hello` or `hello@x.com` → `hello@x.com`, lower-cased; empty stays empty. */
export function fullAddress(value: string, domain: string): string {
    const trimmed = value.trim().toLowerCase();
    if (!trimmed) {
        return '';
    }

    return trimmed.includes('@') ? trimmed : `${trimmed}@${domain}`;
}

/** The addresses a sender may put in From. What's typed but not yet added still counts on save. */
export function FromAddresses({
    domain,
    value,
    onChange,
    pending,
    onPendingChange,
    error,
}: {
    domain: string;
    value: string[];
    onChange: (froms: string[]) => void;
    pending: string;
    onPendingChange: (pending: string) => void;
    error?: string;
}) {
    const inputId = useId();

    function add() {
        const address = fullAddress(pending, domain);
        if (address && !value.includes(address)) {
            onChange([...value, address]);
        }
        onPendingChange('');
    }

    return (
        <fieldset className="flex flex-col gap-1.5">
            <legend className="mb-1.5 text-[13px] font-medium">May send as</legend>
            {value.map((from) => (
                <div key={from} className="flex items-center justify-between rounded-md border px-2.5 py-1">
                    <span className="font-mono text-[13px]">{from}</span>
                    <Button
                        type="button"
                        variant="ghost"
                        size="icon-sm"
                        aria-label={`Remove ${from}`}
                        onClick={() => onChange(value.filter((f) => f !== from))}
                    >
                        <X className="size-3.5" aria-hidden />
                    </Button>
                </div>
            ))}
            <div className="flex items-center gap-1.5">
                <Input
                    id={inputId}
                    aria-label="Another From address"
                    value={pending}
                    onChange={(event) => onPendingChange(event.target.value)}
                    onKeyDown={(event) => {
                        if (event.key === 'Enter') {
                            event.preventDefault();
                            add();
                        }
                    }}
                    placeholder="hello"
                    autoComplete="off"
                    spellCheck={false}
                    className="min-w-0 flex-1 font-mono"
                />
                <span className="font-mono text-[13px] text-muted-foreground">@{domain}</span>
                <Button type="button" variant="outline" size="sm" onClick={add}>
                    Add
                </Button>
            </div>
            <p className="text-xs text-muted-foreground">
                Doesn't need to be a real mailbox. Replies go wherever the address delivers, or bounce if it doesn't
                exist.
            </p>
            <FieldError message={error} />
        </fieldset>
    );
}
