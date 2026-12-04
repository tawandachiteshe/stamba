import { Link, router, usePage } from '@inertiajs/react';
import { Check, Download, RefreshCw } from 'lucide-react';
import { useState } from 'react';

import { CopyButton } from '@/components/copy-button';
import { FieldError } from '@/components/field-error';
import { StatusPill, type Tone } from '@/components/status-pill';
import { Button } from '@/components/ui/button';
import {
    Dialog,
    DialogClose,
    DialogContent,
    DialogDescription,
    DialogFooter,
    DialogHeader,
    DialogTitle,
    DialogTrigger,
} from '@/components/ui/dialog';
import { Input } from '@/components/ui/input';
import { Label } from '@/components/ui/label';
import AppLayout from '@/layouts/AppLayout';
import { ago } from '@/lib/time';
import { cn } from '@/lib/utils';

type Status = 'found' | 'pending' | 'mismatch';
type KeyStatus = 'publishing' | 'active' | 'retiring';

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

interface KeyView {
    id: number;
    selector: string;
    bits: number;
    status: KeyStatus;
    createdAt: string;
    activatedAt: string | null;
    retireAt: string | null;
    record: { host: string; value: string } | null;
}

interface Props {
    domain: {
        name: string;
        owners: string[];
        quotaGb: number;
        catchAll: string | null;
        dnsHost: string | null;
        createdAt: string;
    };
    checks: CheckRow[];
    checkedAt: string | null;
    keys: KeyView[];
    canRotate: boolean;
    canDelete: boolean;
}

const HEALTH: Record<Status, { tone: Tone; word: string }> = {
    found: { tone: 'ok', word: 'passing' },
    pending: { tone: 'warn', word: 'missing' },
    mismatch: { tone: 'bad', word: 'failing' },
};

const NAMES: Record<string, string> = {
    mx: 'MX',
    spf: 'SPF',
    dkim: 'DKIM',
    dmarc: 'DMARC',
    autoconfig: 'Autoconfig',
    autodiscover: 'Autodiscover',
    caldav: 'CalDAV',
    carddav: 'CardDAV',
};

function day(iso: string): string {
    return new Date(iso).toLocaleDateString('en-GB', { day: 'numeric', month: 'short', year: 'numeric' });
}

export default function DomainShow({ domain, checks, checkedAt, keys, canRotate, canDelete }: Props) {
    const [rechecking, setRechecking] = useState(false);
    const base = `/domains/${domain.name}`;

    function recheck() {
        setRechecking(true);
        router.post(`${base}/dns-checks`, {}, { preserveScroll: true, onFinish: () => setRechecking(false) });
    }

    const owner = domain.owners.length > 0 ? `Owner ${domain.owners.join(', ')}` : 'No owner yet';

    return (
        <AppLayout title={domain.name}>
            <div className="flex flex-col gap-6">
                <div className="flex flex-wrap items-end justify-between gap-4">
                    <div className="flex flex-col gap-1.5">
                        <Link href="/domains" className="text-[13px] text-muted-foreground hover:underline">
                            Domains
                        </Link>
                        <h1 className="font-mono text-[22px] leading-7 font-semibold">{domain.name}</h1>
                        <p className="text-[13px] text-muted-foreground">
                            {owner} · added {day(domain.createdAt)} · {domain.quotaGb} GB
                            {domain.catchAll && (
                                <>
                                    {' '}
                                    · catch-all to <span className="font-mono">{domain.catchAll}</span>
                                </>
                            )}
                        </p>
                    </div>
                    <div className="flex gap-2">
                        <Button variant="outline" asChild>
                            <a href={`${base}/records/zone`} download>
                                <Download aria-hidden />
                                Download zone file
                            </a>
                        </Button>
                        <Button variant="outline" asChild>
                            <Link href={`${base}/records`}>DNS records</Link>
                        </Button>
                        <Button onClick={recheck} disabled={rechecking}>
                            <RefreshCw aria-hidden className={cn(rechecking && 'animate-spin')} />
                            {rechecking ? 'Checking…' : 'Recheck DNS'}
                        </Button>
                    </div>
                </div>

                <div className="grid items-start gap-6 lg:grid-cols-[minmax(0,1fr)_340px]">
                    <Health checks={checks} checkedAt={checkedAt} />
                    <DkimCard keys={keys} canRotate={canRotate} base={base} dnsHost={domain.dnsHost} />
                </div>

                {canDelete && <DangerZone name={domain.name} base={base} />}
            </div>
        </AppLayout>
    );
}

function Health({ checks, checkedAt }: { checks: CheckRow[]; checkedAt: string | null }) {
    return (
        <section className="rounded-lg border bg-card">
            <header className="flex items-center justify-between border-b px-4 py-3">
                <h2 className="text-[15px] font-semibold">Health</h2>
                <span className="text-xs text-muted-foreground">
                    {checkedAt ? `Checked ${ago(checkedAt)}` : 'Not checked yet'}
                </span>
            </header>
            {checks.length === 0 && (
                <p className="px-4 py-4 text-[13px] text-muted-foreground">
                    Recheck DNS to see which records are in place. Checks also run every 15 minutes.
                </p>
            )}
            {checks.map((check) => (
                <div
                    key={`${check.type}-${check.host}`}
                    className="flex flex-col gap-2 border-b px-4 py-3 last:border-b-0"
                >
                    <div className="flex flex-wrap items-center gap-3">
                        <StatusPill tone={HEALTH[check.status].tone} className="min-w-[76px] justify-center">
                            {HEALTH[check.status].word}
                        </StatusPill>
                        <span className="w-[100px] text-[13px] font-medium">
                            {NAMES[check.purpose] ?? check.purpose}
                        </span>
                        <span className="min-w-0 flex-1 truncate font-mono text-[12.5px] text-muted-foreground">
                            {check.status === 'pending' ? `Not visible yet at ${check.host}` : (check.found ?? '')}
                        </span>
                    </div>
                    {check.status === 'mismatch' && (
                        <div className="grid grid-cols-[80px_minmax(0,1fr)] items-start gap-x-3 gap-y-1.5 text-[12.5px]">
                            <span className="pt-1.5 text-muted-foreground">Expected</span>
                            <div className="rounded-md border bg-muted px-2.5 py-1.5 font-mono break-all">
                                {check.expected}
                            </div>
                            <span className="pt-1.5 text-muted-foreground">Found</span>
                            <div className="rounded-md border border-danger bg-muted px-2.5 py-1.5 font-mono break-all">
                                {check.found}
                            </div>
                            <span />
                            <p className="text-danger">{check.hint}</p>
                        </div>
                    )}
                    {check.status !== 'mismatch' && check.hint && (
                        <p className="text-[12.5px] text-muted-foreground">{check.hint}</p>
                    )}
                </div>
            ))}
        </section>
    );
}

type Step = 'done' | 'now' | 'next';

function RotationSteps({ steps }: { steps: [string, string, Step][] }) {
    return (
        <ol className="flex flex-col gap-3">
            {steps.map(([label, detail, state], index) => (
                <li key={label} className="flex gap-2.5" aria-current={state === 'now' ? 'step' : undefined}>
                    <span
                        className={cn(
                            'flex size-[22px] shrink-0 items-center justify-center rounded-full border font-mono text-[11px] font-medium',
                            state === 'done' && 'border-foreground bg-foreground text-background',
                            state === 'now' && 'border-foreground',
                            state === 'next' && 'border-input',
                        )}
                    >
                        {state === 'done' ? <Check className="size-3" strokeWidth={3} aria-hidden /> : index + 1}
                    </span>
                    <div className="flex flex-col">
                        <span
                            className={cn(
                                'text-[13px]',
                                state === 'now' && 'font-semibold',
                                state === 'next' && 'text-muted-foreground',
                            )}
                        >
                            {label}
                        </span>
                        <span className="text-xs text-muted-foreground">{detail}</span>
                    </div>
                </li>
            ))}
        </ol>
    );
}

function DkimCard({
    keys,
    canRotate,
    base,
    dnsHost,
}: {
    keys: KeyView[];
    canRotate: boolean;
    base: string;
    dnsHost: string | null;
}) {
    const { errors } = usePage<{ errors: Record<string, string> }>().props;
    const [busy, setBusy] = useState(false);
    const active = keys.find((k) => k.status === 'active');
    const next = keys.find((k) => k.status === 'publishing');
    const retiring = keys.find((k) => k.status === 'retiring');
    const rotating = next !== undefined || retiring !== undefined;

    function start() {
        setBusy(true);
        router.post(`${base}/dkim-keys`, {}, { preserveScroll: true, onFinish: () => setBusy(false) });
    }

    function cancel(key: KeyView) {
        setBusy(true);
        router.delete(`${base}/dkim-keys/${key.id}`, { preserveScroll: true, onFinish: () => setBusy(false) });
    }

    return (
        <section className="flex flex-col gap-4 rounded-lg border bg-card p-4">
            <div className="flex items-center justify-between">
                <h2 className="text-[15px] font-semibold">DKIM key</h2>
                {rotating && <StatusPill tone="warn">Rotating</StatusPill>}
            </div>
            <dl className="flex flex-col gap-2 text-[13px]">
                <div className="flex flex-col">
                    <dt className="text-xs text-muted-foreground">Signing with</dt>
                    <dd className="font-mono">
                        {active
                            ? `${active.selector} · RSA ${active.bits}${active.activatedAt ? ` · since ${day(active.activatedAt)}` : ''}`
                            : 'No key yet'}
                    </dd>
                </div>
                {next && (
                    <div className="flex flex-col">
                        <dt className="text-xs text-muted-foreground">Next key</dt>
                        <dd className="font-mono">
                            {next.selector} · RSA {next.bits} · made {ago(next.createdAt)}
                        </dd>
                    </div>
                )}
                {retiring && (
                    <div className="flex flex-col">
                        <dt className="text-xs text-muted-foreground">Old key</dt>
                        <dd className="font-mono">
                            {retiring.selector}
                            {retiring.retireAt && ` · removed ${day(retiring.retireAt)}`}
                        </dd>
                    </div>
                )}
            </dl>

            {next?.record && (
                <>
                    <RotationSteps
                        steps={[
                            ['Generate new key', `${next.selector}, ${ago(next.createdAt)}`, 'done'],
                            ['Publish it in DNS', 'Add the TXT record below', 'now'],
                            [
                                'Wait until visible',
                                `Needs ${dnsHost ?? 'your DNS host'}, 1.1.1.1 and 8.8.8.8 to see it`,
                                'next',
                            ],
                            ['Sign with the new key', 'Automatic once step 3 passes', 'next'],
                            ['Retire the old key', '7 days later, so mail already in transit still verifies', 'next'],
                        ]}
                    />
                    <div className="flex flex-col gap-2 rounded-md border bg-muted p-3">
                        <p className="text-xs text-muted-foreground">
                            Add this record at {dnsHost ?? 'your DNS host'}. Keep the old one until step 5.
                        </p>
                        <div className="flex items-center gap-2">
                            <span className="inline-flex h-[22px] items-center rounded-[5px] border border-input px-1.5 font-mono text-xs">
                                TXT
                            </span>
                            <span className="font-mono text-[13px] font-medium">{next.record.host}</span>
                        </div>
                        <div className="max-h-24 overflow-auto font-mono text-xs break-all">{next.record.value}</div>
                        <CopyButton text={next.record.value} label="Copy value" icon />
                    </div>
                    {canRotate && (
                        <Button variant="outline" onClick={() => cancel(next)} disabled={busy} className="self-start">
                            Cancel rotation
                        </Button>
                    )}
                </>
            )}

            {!next && retiring && (
                <RotationSteps
                    steps={[
                        ['Generate new key', active?.selector ?? '', 'done'],
                        ['Publish it in DNS', 'Done', 'done'],
                        ['Wait until visible', 'Seen everywhere', 'done'],
                        [
                            'Sign with the new key',
                            active?.activatedAt ? `Since ${day(active.activatedAt)}` : 'Done',
                            'done',
                        ],
                        [
                            'Retire the old key',
                            retiring.retireAt
                                ? `On ${day(retiring.retireAt)}. After that, delete the ${retiring.selector}._domainkey record.`
                                : 'Soon',
                            'now',
                        ],
                    ]}
                />
            )}

            {!rotating && canRotate && (
                <div className="flex flex-col gap-2">
                    <p className="text-xs text-muted-foreground">
                        Changing the key makes a new one next to the current key. Mail keeps being signed with the
                        current key until DNS serves the new one everywhere.
                    </p>
                    <Button variant="outline" onClick={start} disabled={busy} className="self-start">
                        {busy ? 'Making a new key…' : 'Change key'}
                    </Button>
                </div>
            )}
            <FieldError message={errors.key} />
        </section>
    );
}

function DangerZone({ name, base }: { name: string; base: string }) {
    const [typed, setTyped] = useState('');
    const [busy, setBusy] = useState(false);

    return (
        <section className="flex flex-wrap items-center justify-between gap-4 rounded-lg border p-4">
            <div className="flex flex-col gap-0.5">
                <h2 className="text-[15px] font-semibold">Delete this domain</h2>
                <p className="text-[13px] text-muted-foreground">
                    Removes it from the dashboard and its signing keys and catch-all from the mail server.
                </p>
            </div>
            <Dialog onOpenChange={() => setTyped('')}>
                <DialogTrigger asChild>
                    <Button variant="outline">Delete domain</Button>
                </DialogTrigger>
                <DialogContent>
                    <DialogHeader>
                        <DialogTitle>Delete {name}?</DialogTitle>
                        <DialogDescription>
                            The server stops signing mail for {name} and drops its catch-all. Its DNS check history is
                            deleted too. Your DNS records stay where they are; remove them at your DNS host.
                        </DialogDescription>
                    </DialogHeader>
                    <div className="flex flex-col gap-1.5">
                        <Label htmlFor="confirm-name">
                            Type <span className="font-mono">{name}</span> to confirm
                        </Label>
                        <Input
                            id="confirm-name"
                            value={typed}
                            onChange={(event) => setTyped(event.target.value)}
                            autoComplete="off"
                            spellCheck={false}
                            className="font-mono"
                        />
                    </div>
                    <DialogFooter>
                        <DialogClose asChild>
                            <Button variant="outline">Cancel</Button>
                        </DialogClose>
                        <Button
                            variant="destructive"
                            disabled={typed.trim().toLowerCase() !== name || busy}
                            onClick={() => {
                                setBusy(true);
                                router.delete(base, { onFinish: () => setBusy(false) });
                            }}
                        >
                            Delete domain
                        </Button>
                    </DialogFooter>
                </DialogContent>
            </Dialog>
        </section>
    );
}
