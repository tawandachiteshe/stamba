import { RefreshCw } from 'lucide-react';
import { useState } from 'react';

import { CopyButton } from '@/components/copy-button';
import { FieldError } from '@/components/field-error';
import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import { Label } from '@/components/ui/label';
import { postJson } from '@/lib/http';
import { cn } from '@/lib/utils';

/** Asks the server for a fresh five-word passphrase. */
export async function suggestPassword(): Promise<string> {
    const { password } = await postJson<{ password: string }>('/password-suggestions');

    return password;
}

/** A visible password input with regenerate and copy, for a new mailbox. */
export function PasswordField({
    value,
    onChange,
    error,
    help,
}: {
    value: string;
    onChange: (value: string) => void;
    error?: string;
    help: string;
}) {
    const [fetching, setFetching] = useState(false);

    async function regenerate() {
        setFetching(true);
        try {
            onChange(await suggestPassword());
        } finally {
            setFetching(false);
        }
    }

    return (
        <div className="flex flex-col gap-1.5">
            <Label htmlFor="password">Password</Label>
            <div className="flex items-center gap-1">
                <Input
                    id="password"
                    value={value}
                    onChange={(event) => onChange(event.target.value)}
                    autoComplete="new-password"
                    spellCheck={false}
                    required
                    className="min-w-0 flex-1 font-mono text-[13px]"
                    aria-invalid={error ? true : undefined}
                />
                <Button
                    type="button"
                    variant="ghost"
                    size="icon-sm"
                    onClick={() => void regenerate()}
                    disabled={fetching}
                    aria-label="Generate another password"
                    title="Generate another password"
                >
                    <RefreshCw className={cn('size-3.5', fetching && 'animate-spin')} aria-hidden />
                </Button>
                <CopyButton text={value} accessibleName="Copy the password" />
            </div>
            <FieldError message={error} />
            <p className="text-xs text-muted-foreground">{help}</p>
        </div>
    );
}

/** Storage presets, greyed out past what the domain has left. */
export function QuotaPicker({
    presets,
    value,
    free,
    onChange,
    error,
}: {
    presets: number[];
    value: number;
    free: number;
    onChange: (gb: number) => void;
    error?: string;
}) {
    return (
        <fieldset className="flex flex-col gap-1.5">
            <legend className="mb-1.5 text-[13px] font-medium">Storage limit</legend>
            <div className="flex flex-wrap gap-1.5">
                {presets.map((gb) => (
                    <button
                        key={gb}
                        type="button"
                        aria-pressed={value === gb}
                        disabled={gb > free}
                        onClick={() => onChange(gb)}
                        className={cn(
                            'h-8 rounded-md border px-3 text-[13px] tabular-nums disabled:opacity-40',
                            value === gb
                                ? 'border-foreground font-medium'
                                : 'border-input text-muted-foreground hover:text-foreground',
                        )}
                    >
                        {gb} GB
                    </button>
                ))}
            </div>
            <FieldError message={error} />
        </fieldset>
    );
}
