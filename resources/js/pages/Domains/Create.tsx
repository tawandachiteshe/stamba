import { Form, Link } from '@inertiajs/react';
import { X } from 'lucide-react';
import { useState } from 'react';

import { DomainSteps } from '@/components/domain-steps';
import { FieldError } from '@/components/field-error';
import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import { Label } from '@/components/ui/label';
import AppLayout from '@/layouts/AppLayout';

/** Mirrors the server's check so mistakes show while typing; the server still decides. */
const DOMAIN = /^(?!-)[a-z0-9-]{1,63}(?<!-)(\.(?!-)[a-z0-9-]{1,63}(?<!-))+$/;

export default function CreateDomain() {
    const [name, setName] = useState('');
    const [catchAll, setCatchAll] = useState<'none' | 'address'>('none');
    const typed = name.trim().toLowerCase();
    const looksWrong = typed !== '' && !DOMAIN.test(typed);

    return (
        <AppLayout title="Add a domain" width="form">
            <div className="flex flex-col gap-6">
                <div className="flex flex-col gap-1.5">
                    <Link href="/domains" className="text-[13px] text-muted-foreground hover:underline">
                        Domains
                    </Link>
                    <h1 className="text-[22px] leading-7 font-semibold tracking-[-0.01em]">Add a domain</h1>
                </div>
                <DomainSteps current={1} />
                <Form action="/domains" method="post" className="flex flex-col gap-5 rounded-lg border bg-card p-6">
                    {({ errors, processing }) => (
                        <>
                            <div className="flex flex-col gap-1.5">
                                <Label htmlFor="name">Domain name</Label>
                                <Input
                                    id="name"
                                    name="name"
                                    value={name}
                                    onChange={(event) => setName(event.target.value)}
                                    placeholder="example.co.zw"
                                    autoComplete="off"
                                    spellCheck={false}
                                    required
                                    autoFocus
                                    className="max-w-[420px] font-mono"
                                    aria-invalid={errors.name || looksWrong ? true : undefined}
                                />
                                {looksWrong && !errors.name && (
                                    <p className="flex items-center gap-1.5 text-xs text-danger">
                                        <X className="size-3" strokeWidth={3} aria-hidden />
                                        That is not a valid domain name. Use something like example.co.zw, without
                                        http:// or a path.
                                    </p>
                                )}
                                <FieldError message={errors.name} />
                            </div>
                            <div className="flex max-w-[520px] flex-col gap-1.5">
                                <Label htmlFor="catch_all_choice">Catch-all (optional)</Label>
                                <select
                                    id="catch_all_choice"
                                    value={catchAll}
                                    onChange={(event) => setCatchAll(event.target.value as 'none' | 'address')}
                                    className="h-9 rounded-md border border-input bg-card px-2.5"
                                >
                                    <option value="none">None. Mail to unknown addresses bounces</option>
                                    <option value="address">Deliver to another address…</option>
                                </select>
                                {catchAll === 'address' && (
                                    <Input
                                        name="catch_all"
                                        type="email"
                                        placeholder="info@example.co.zw"
                                        required
                                        className="font-mono"
                                        aria-label="Catch-all address"
                                        aria-invalid={errors.catch_all ? true : undefined}
                                    />
                                )}
                                <FieldError message={errors.catch_all} />
                                <p className="text-xs text-muted-foreground">
                                    A catch-all receives mail sent to any address that doesn't exist. It also collects a
                                    lot of spam, so most domains leave it off.
                                </p>
                            </div>
                            <div className="flex justify-end gap-2 border-t pt-4">
                                <Button variant="outline" asChild>
                                    <Link href="/domains">Cancel</Link>
                                </Button>
                                <Button type="submit" disabled={processing || typed === '' || looksWrong}>
                                    {processing ? 'Creating its signing key…' : 'Continue to DNS records'}
                                </Button>
                            </div>
                        </>
                    )}
                </Form>
            </div>
        </AppLayout>
    );
}
