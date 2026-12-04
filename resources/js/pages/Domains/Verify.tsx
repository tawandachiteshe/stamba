import { Link, router } from '@inertiajs/react';
import { useCallback, useEffect, useState } from 'react';

import { DomainSteps } from '@/components/domain-steps';
import { PURPOSE_NAMES, RecordTable, Td, Th, TypeTag } from '@/components/dns';
import { StatusMark, type Tone } from '@/components/status-pill';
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

function need(row: CheckRow): string {
    if (row.required) {
        return 'Needed for mail';
    }

    return row.purpose === 'dmarc' ? 'Recommended' : 'For mail apps';
}

function summary(records: CheckRow[], canContinue: boolean): string {
    const found = records.filter((r) => r.status === 'found').length;
    const head = `${found} of ${records.length} records found`;
    if (!canContinue) {
        const waiting = records.filter((r) => r.required && r.status !== 'found').map((r) => PURPOSE_NAMES[r.purpose]);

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
        <AppLayout title={`Verify ${domain}`}>
            <div className="flex max-w-[1040px] flex-col gap-6">
                <div className="flex flex-col gap-1.5">
                    <Link href="/domains" className="text-[13px] text-muted-foreground hover:underline">
                        Domains
                    </Link>
                    <h1 className="text-[22px] leading-7 font-semibold tracking-[-0.01em]">
                        Add <span className="font-mono font-medium">{domain}</span>
                    </h1>
                </div>
                <DomainSteps current={3} />
                <div className="flex flex-wrap items-end justify-between gap-4">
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
                        <span className="text-[13px] text-muted-foreground tabular-nums" aria-live="polite">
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
                    <RecordTable
                        head={
                            <>
                                <Th className="w-[140px]">Status</Th>
                                <Th className="w-[72px]">Type</Th>
                                <Th className="w-[190px]">Name</Th>
                                <Th>What DNS answers</Th>
                            </>
                        }
                    >
                        {records.map((row) => (
                            <tr key={`${row.type}-${row.host}`} className="border-b last:border-b-0">
                                <Td>
                                    <StatusMark tone={STATUS[row.status].tone}>{STATUS[row.status].label}</StatusMark>
                                </Td>
                                <Td>
                                    <TypeTag type={row.type} />
                                </Td>
                                <Td>
                                    <div className="flex flex-col gap-0.5">
                                        <span className="font-mono text-[13px] font-medium break-all">{row.host}</span>
                                        <span className="text-xs text-muted-foreground">
                                            {PURPOSE_NAMES[row.purpose]}, {need(row).toLowerCase()}
                                        </span>
                                    </div>
                                </Td>
                                <Td>
                                    {row.status === 'mismatch' ? (
                                        <dl className="grid grid-cols-[72px_minmax(0,1fr)] gap-x-3 gap-y-1 text-[12.5px]">
                                            <dt className="text-muted-foreground">Expected</dt>
                                            <dd className="font-mono break-all">{row.expected}</dd>
                                            <dt className="text-muted-foreground">Found</dt>
                                            <dd className="font-mono break-all text-danger">{row.found}</dd>
                                            <dd className="col-start-2 pt-1 text-[13px]">{row.hint}</dd>
                                        </dl>
                                    ) : (
                                        <div className="flex flex-col gap-1">
                                            <span className="line-clamp-2 font-mono text-[12.5px] break-all text-muted-foreground">
                                                {row.found ?? 'Nothing yet'}
                                            </span>
                                            {row.hint && (
                                                <p className="text-[12.5px] text-muted-foreground">{row.hint}</p>
                                            )}
                                        </div>
                                    )}
                                </Td>
                            </tr>
                        ))}
                    </RecordTable>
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
                                <Link href={`/domains/${domain}/first-mailbox`}>Continue</Link>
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
