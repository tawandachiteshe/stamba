import { Link, useForm } from '@inertiajs/react';
import { useEffect } from 'react';

import { DomainSteps } from '@/components/domain-steps';
import { FieldError } from '@/components/field-error';
import { PasswordField, QuotaPicker, suggestPassword } from '@/components/password-field';
import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import { Label } from '@/components/ui/label';
import AppLayout from '@/layouts/AppLayout';

interface Props {
    domain: string;
    freeGb: number;
    quotaPresets: number[];
}

export default function FirstMailbox({ domain, freeGb, quotaPresets }: Props) {
    const form = useForm({
        local_part: 'admin',
        display_name: '',
        password: '',
        quota_gb: Math.min(5, freeGb),
    });

    useEffect(() => {
        void suggestPassword().then((password) => form.setData('password', password));
        // Once, when the step opens.
    }, []);

    const local = form.data.local_part.trim().toLowerCase() || 'admin';
    const person = form.data.display_name.trim().split(/\s+/)[0];

    function submit(event: React.FormEvent) {
        event.preventDefault();
        form.post(`/domains/${domain}/first-mailbox`);
    }

    return (
        <AppLayout title={`First mailbox for ${domain}`}>
            <div className="flex max-w-[1040px] flex-col gap-6">
                <div className="flex flex-col gap-1.5">
                    <Link href="/domains" className="text-[13px] text-muted-foreground hover:underline">
                        Domains
                    </Link>
                    <h1 className="text-[22px] leading-7 font-semibold tracking-[-0.01em]">
                        Add <span className="font-mono font-medium">{domain}</span>
                    </h1>
                </div>
                <DomainSteps current={4} />

                <form onSubmit={submit} className="flex max-w-[520px] flex-col gap-5">
                    <div className="flex flex-col gap-1.5">
                        <Label htmlFor="local_part">Address</Label>
                        <div className="flex items-center gap-1.5">
                            <Input
                                id="local_part"
                                value={form.data.local_part}
                                onChange={(event) => form.setData('local_part', event.target.value)}
                                autoComplete="off"
                                spellCheck={false}
                                required
                                className="w-[200px] font-mono"
                                aria-invalid={form.errors.local_part ? true : undefined}
                            />
                            <span className="font-mono text-muted-foreground">@{domain}</span>
                        </div>
                        <FieldError message={form.errors.local_part} />
                        <p className="text-xs text-muted-foreground">
                            <span className="font-mono">postmaster@</span> and <span className="font-mono">abuse@</span>{' '}
                            are created as aliases to <span className="font-mono">{local}@</span>. Other mail servers
                            expect those addresses to exist.
                        </p>
                    </div>

                    <div className="flex flex-col gap-1.5">
                        <Label htmlFor="display_name">Display name</Label>
                        <Input
                            id="display_name"
                            value={form.data.display_name}
                            onChange={(event) => form.setData('display_name', event.target.value)}
                            placeholder="Rudo Moyo"
                        />
                        <FieldError message={form.errors.display_name} />
                    </div>

                    <PasswordField
                        value={form.data.password}
                        onChange={(value) => form.setData('password', value)}
                        error={form.errors.password}
                        help={`Shown once. Give it to ${person || 'them'} by phone or in person, not by email to this same domain.`}
                    />

                    <div className="flex flex-col gap-1.5">
                        <QuotaPicker
                            presets={quotaPresets}
                            value={form.data.quota_gb}
                            free={freeGb}
                            onChange={(gb) => form.setData('quota_gb', gb)}
                            error={form.errors.quota_gb}
                        />
                        <p className="text-xs text-muted-foreground">
                            {domain} has {freeGb} GB for its mailboxes.
                        </p>
                    </div>

                    <div className="flex items-center gap-4 border-t pt-5">
                        <Button type="submit" disabled={form.processing || !form.data.password}>
                            {form.processing ? 'Creating…' : 'Create mailbox'}
                        </Button>
                        <Link href={`/domains/${domain}`} className="text-[13px] text-muted-foreground hover:underline">
                            Skip for now
                        </Link>
                    </div>
                </form>
            </div>
        </AppLayout>
    );
}
