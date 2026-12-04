import { Link, router } from '@inertiajs/react';
import { useCallback, useEffect, useState } from 'react';

import { DomainSteps } from '@/components/domain-steps';
import { StatusPill, type Tone } from '@/components/status-pill';
import { Button } from '@/components/ui/button';
import AppLayout from '@/layouts/AppLayout';
import { ago } from '@/lib/time';

/** Matches the design: new records usually show within a few checks. */
const RECHECK_SECONDS = 30;

type Status = 'found' | 'pending' | 'mismatch';

interface CheckRow {
    type: string;
    host: string;
    purpose: string;
    required: boolean;
    status: Status;
    expected: string;
    found: string | null;
    hint: string | null;
}

interface Props {
    domain: string;
    dnsHost: string | null;
    records: CheckRow[];
    checkedAt: string | null;
    canContinue: boolean;
}

const STATUS: Record<Status, { tone: Tone; label: string }> = {
    found: { tone: 'ok', label: 'Found' },
    pending: { tone: 'warn', label: 'Not visible yet' },
    mismatch: { tone: 'bad', label: 'Mismatch' },
};

const NAMES: Record<string, string> = { mx: 'MX', spf: 'SPF', dkim: 'DKIM', dmarc: 'DMARC' };

function need(row: CheckRow): string {
    if (row.required) {
        return row.purpose === 'mx' ? 'Required' : `Required · ${NAMES[row.purpose]}`;
    }

    return row.purpose === 'dmarc' ? 'Recommended · DMARC' : 'App setup';
}

function summary(records: CheckRow[], canContinue: boolean): string {
    const found = records.filter((r) => r.status === 'found').length;
    const head = `${found} of ${records.length} records found`;
    if (!canContinue) {
        const waiting = records.filter((r) => r.required && r.status !== 'found').map((r) => NAMES[r.purpose]);

        return `${head}. Waiting for ${waiting.join(', ')} before mail can flow.`;
    }
    const toFix = records.length - found;
    if (toFix === 0) {
        return `${head}. Everything is in place.`;
    }

    return `${head}. Mail can flow; ${toFix} ${toFix === 1 ? 'record needs' : 'records need'} fixing.`;
}

export default function VerifyDomain({ domain, dnsHost, records, checkedAt, canContinue }: Props) {
    const [secs, setSecs] = useState(RECHECK_SECONDS);
    const [checking, setChecking] = useState(false);

    const checkNow = useCallback(() => {
        setChecking(true);
        router.post(
            `/domains/${domain}/dns-checks`,
            {},
            {
                preserveScroll: true,
                preserveState: true,
                onFinish: () => {
                    setChecking(false);
                    setSecs(RECHECK_SECONDS);
                },
            },
        );
    }, [domain]);

    useEffect(() => {
        if (checkedAt === null) {
            checkNow();
        }
        // Only on arrival with no check yet; later checks come from the countdown.
    }, [checkedAt, checkNow]);

    useEffect(() => {
        if (checking) {
            return;
        }
        const timer = setInterval(() => setSecs((s) => s - 1), 1000);

        return () => clearInterval(timer);
    }, [checking]);

    useEffect(() => {
        if (secs <= 0 && !checking) {
            checkNow();
        }
    }, [secs, checking, checkNow]);

    const found = records.filter((r) => r.status === 'found').length;

    return (
        <AppLayout title={`Verify ${domain}`} width="form">
            <div className="flex flex-col gap-6">
                <div className="flex flex-col gap-1.5">
                    <Link href="/domains" className="text-[13px] text-muted-foreground hover:underline">
                        Domains
                    </Link>
                    <h1 className="text-[22px] leading-7 font-semibold tracking-[-0.01em]">
                        Add <span className="font-mono font-medium">{domain}</span>
                    </h1>
                </div>
                <DomainSteps current={3} />
                <div className="flex flex-wrap items-center justify-between gap-4 rounded-lg border bg-card p-4">
                    <div className="flex min-w-[260px] flex-1 flex-col gap-1.5">
                        <span className="font-medium">
                            {records.length === 0 ? 'Looking up the records…' : summary(records, canContinue)}
                        </span>
                        <div
                            role="progressbar"
                            aria-label="Records found"
                            aria-valuenow={found}
                            aria-valuemin={0}
                            aria-valuemax={records.length}
                            className="h-1.5 max-w-[420px] overflow-hidden rounded-[3px] bg-muted"
                        >
                            <span
                                className="block h-1.5 bg-foreground transition-[width]"
                                style={{ width: records.length ? `${(found / records.length) * 100}%` : '0%' }}
                            />
                        </div>
                        <span className="text-[12.5px] text-muted-foreground">
                            Asked {dnsHost ? `${dnsHost}'s` : "the domain's"} own nameservers, plus 1.1.1.1 and 8.8.8.8.
                            New records usually show within 5 minutes.
                            {checkedAt && ` Last checked ${ago(checkedAt)}.`}
                        </span>
                    </div>
                    <div className="flex items-center gap-3">
                        <span className="font-mono text-[13px] text-muted-foreground" aria-live="polite">
                            {checking
                                ? 'Checking…'
                                : `Checking again in 0:${String(Math.max(secs, 0)).padStart(2, '0')}`}
                        </span>
                        <Button variant="outline" onClick={checkNow} disabled={checking}>
                            Check now
                        </Button>
                    </div>
                </div>
                {records.length > 0 && (
                    <div className="rounded-lg border bg-card">
                        {records.map((row) => (
                            <div
                                key={`${row.type}-${row.host}`}
                                className="flex flex-col gap-2 border-b px-4 py-3 last:border-b-0"
                            >
                                <div className="flex flex-wrap items-center gap-3">
                                    <span className="inline-flex h-[22px] min-w-[52px] items-center justify-center rounded-[5px] border border-input font-mono text-xs">
                                        {row.type}
                                    </span>
                                    <span className="font-mono text-[13px] font-medium">{row.host}</span>
                                    <span className="text-xs text-muted-foreground">{need(row)}</span>
                                    <StatusPill tone={STATUS[row.status].tone} className="ml-auto">
                                        {STATUS[row.status].label}
                                    </StatusPill>
                                </div>
                                {row.status === 'mismatch' ? (
                                    <div className="grid grid-cols-[80px_minmax(0,1fr)] items-start gap-x-3 gap-y-1.5 text-[12.5px]">
                                        <span className="pt-1.5 text-muted-foreground">Expected</span>
                                        <div className="rounded-md border bg-muted px-2.5 py-1.5 font-mono break-all">
                                            {row.expected}
                                        </div>
                                        <span className="pt-1.5 text-muted-foreground">Found</span>
                                        <div className="rounded-md border border-danger bg-muted px-2.5 py-1.5 font-mono break-all">
                                            {row.found}
                                        </div>
                                        <span />
                                        <p className="text-danger">{row.hint}</p>
                                    </div>
                                ) : (
                                    row.hint && <p className="text-[12.5px] text-muted-foreground">{row.hint}</p>
                                )}
                            </div>
                        ))}
                    </div>
                )}
                <div className="flex flex-wrap items-center justify-between gap-3 border-t pt-4">
                    <p className="max-w-[520px] text-[12.5px] text-muted-foreground">
                        MX, SPF and DKIM are needed before mail can flow. DMARC and the app-setup records can be fixed
                        later from the domain page.
                    </p>
                    <div className="flex gap-2">
                        <Button variant="outline" asChild>
                            <Link href={`/domains/${domain}/records`}>Back to records</Link>
                        </Button>
                        {canContinue ? (
                            <Button asChild>
                                <Link href={`/domains/${domain}`}>Continue</Link>
                            </Button>
                        ) : (
                            <Button disabled>Continue</Button>
                        )}
                    </div>
                </div>
            </div>
        </AppLayout>
    );
}
