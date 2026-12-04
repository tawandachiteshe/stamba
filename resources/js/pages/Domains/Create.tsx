import { Form, Link } from '@inertiajs/react';
import { Check, X } from 'lucide-react';
import { useEffect, useState } from 'react';

import { DomainSteps } from '@/components/domain-steps';
import { FieldError } from '@/components/field-error';
import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import { Label } from '@/components/ui/label';
import AppLayout from '@/layouts/AppLayout';

/** Mirrors the server's check so mistakes show while typing; the server still decides. */
const DOMAIN = /^(?!-)[a-z0-9-]{1,63}(?<!-)(\.(?!-)[a-z0-9-]{1,63}(?<!-))+$/;

/** What DNS says about the typed name today (GET /domain-lookup). */
type Findings =
    | { state: 'invalid' }
    | { state: 'onServer' }
    | { state: 'unregistered' }
    | {
          state: 'registered';
          dnsHost: string | null;
          nameserver: string | null;
          mx: string[];
          mailProvider: string | null;
          mxIsHere: boolean;
      };

/** Wait for a pause in typing before asking DNS. */
const LOOKUP_DELAY_MS = 500;

function useFindings(name: string, enabled: boolean): Findings | null {
    const [findings, setFindings] = useState<{ name: string; result: Findings } | null>(null);

    useEffect(() => {
        if (!enabled) {
            return;
        }
        const controller = new AbortController();
        const timer = setTimeout(() => {
            fetch(`/domain-lookup?name=${encodeURIComponent(name)}`, {
                headers: { Accept: 'application/json' },
                signal: controller.signal,
            })
                .then((response) => (response.ok ? (response.json() as Promise<Findings>) : null))
                .then((result) => result && setFindings({ name, result }))
                // The hint is a convenience: if the lookup fails, the form still works without it.
                .catch(() => undefined);
        }, LOOKUP_DELAY_MS);

        return () => {
            clearTimeout(timer);
            controller.abort();
        };
    }, [name, enabled]);

    return findings?.name === name ? findings.result : null;
}

function Hint({ findings, name }: { findings: Findings; name: string }) {
    if (findings.state === 'invalid') {
        return null;
    }
    if (findings.state === 'onServer') {
        return (
            <p className="flex items-center gap-1.5 text-xs text-danger">
                <X className="size-3" strokeWidth={3} aria-hidden />
                {name} is already on this server.
            </p>
        );
    }
    if (findings.state === 'unregistered') {
        return (
            <div className="flex flex-col gap-1.5 rounded-lg bg-warning-bg px-3.5 py-3 text-[13px] text-warning">
                <span className="font-medium">DNS has no record of {name}</span>
                <span>
                    Check the spelling, or register it first. You can still add it now and publish the records once it
                    is registered.
                </span>
            </div>
        );
    }
    if (findings.mx.length > 0 && !findings.mxIsHere) {
        return (
            <div className="flex flex-col gap-1.5 rounded-lg bg-warning-bg px-3.5 py-3 text-[13px] text-warning">
                <span className="font-medium">
                    This domain already receives mail at {findings.mailProvider ?? findings.mx[0]}
                </span>
                <span>
                    Its MX points to <span className="font-mono">{findings.mx[0]}</span>. When you change the MX in step
                    2, new mail comes here instead. Copy old mail over before switching.
                </span>
            </div>
        );
    }
    const host = findings.dnsHost ?? findings.nameserver;

    return (
        <div className="flex flex-col gap-1.5 rounded-lg border bg-muted px-3.5 py-3 text-[13px]">
            <span className="flex items-center gap-1.5 font-medium text-success">
                <Check className="size-3" strokeWidth={3} aria-hidden />
                Domain exists and isn't on this server yet
            </span>
            <span className="text-muted-foreground">
                {host && (
                    <>
                        DNS is hosted at <span className="font-mono">{host}</span>
                        {findings.dnsHost && findings.nameserver && (
                            <>
                                {' '}
                                (<span className="font-mono">{findings.nameserver}</span>)
                            </>
                        )}
                        .{' '}
                    </>
                )}
                {findings.mxIsHere
                    ? 'Its MX already points to this server.'
                    : 'It has no MX record yet, so no mail is being received anywhere.'}
            </span>
        </div>
    );
}

export default function CreateDomain() {
    const [name, setName] = useState('');
    const [catchAll, setCatchAll] = useState<'none' | 'address'>('none');
    const typed = name.trim().toLowerCase();
    const looksWrong = typed !== '' && !DOMAIN.test(typed);
    const findings = useFindings(typed, typed !== '' && !looksWrong);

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
                                {findings && !errors.name && <Hint findings={findings} name={typed} />}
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
                                <Button
                                    type="submit"
                                    disabled={
                                        processing || typed === '' || looksWrong || findings?.state === 'onServer'
                                    }
                                >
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
