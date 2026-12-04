import { Link, router, usePage } from '@inertiajs/react';
import { Check, Download, RefreshCw } from 'lucide-react';
import { type ReactNode, useState } from 'react';

import { CopyButton } from '@/components/copy-button';
import { FieldError } from '@/components/field-error';
import { PURPOSE_NAMES, RecordTable, Td, Th, TypeTag } from '@/components/dns';
import { StatusMark, StatusPill, type Tone } from '@/components/status-pill';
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
        catchAll: string[] | null;
        aliases: number;
        mailboxes: number;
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
    found: { tone: 'ok', word: 'Passing' },
    pending: { tone: 'warn', word: 'Missing' },
    mismatch: { tone: 'bad', word: 'Failing' },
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

    return (
        <AppLayout title={domain.name}>
            <div className="flex flex-col gap-6">
                <div className="flex flex-wrap items-end justify-between gap-4">
                    <div className="flex flex-col gap-1.5">
                        <Link href="/domains" className="text-[13px] text-muted-foreground hover:underline">
                            Domains
                        </Link>
                        <h1 className="font-mono text-[24px] leading-8 font-semibold">{domain.name}</h1>
                        <dl className="flex flex-wrap gap-x-6 gap-y-1 text-[13px]">
                            <Fact label="Owner">
                                {domain.owners.length > 0 ? domain.owners.join(', ') : 'None yet'}
                            </Fact>
                            <Fact label="Added">{day(domain.createdAt)}</Fact>
                            <Fact label="Storage">{domain.quotaGb} GB</Fact>
                            <Fact label="Mailboxes">
                                {domain.mailboxes === 0 && canRotate ? (
                                    <Link href={`${base}/first-mailbox`} className="underline underline-offset-2">
                                        None yet, create the first
                                    </Link>
                                ) : (
                                    <Link href="/mailboxes" className="tabular-nums hover:underline">
                                        {domain.mailboxes}
                                    </Link>
                                )}
                            </Fact>
                            <Fact label="Catch-all">
                                {domain.catchAll ? (
                                    <span className="font-mono">{domain.catchAll.join(', ')}</span>
                                ) : (
                                    'Off'
                                )}
                            </Fact>
                        </dl>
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

                <div className="grid items-start gap-8 lg:grid-cols-[minmax(0,1fr)_320px]">
                    <Health checks={checks} checkedAt={checkedAt} />
                    <DkimCard keys={keys} canRotate={canRotate} base={base} dnsHost={domain.dnsHost} />
                </div>

                {canDelete && (
                    <DangerZone name={domain.name} base={base} aliases={domain.aliases} mailboxes={domain.mailboxes} />
                )}
            </div>
        </AppLayout>
    );
}

function Fact({ label, children }: { label: string; children: ReactNode }) {
    return (
        <div className="flex gap-1.5">
            <dt className="text-muted-foreground">{label}</dt>
            <dd>{children}</dd>
        </div>
    );
}

function Health({ checks, checkedAt }: { checks: CheckRow[]; checkedAt: string | null }) {
    return (
        <section className="flex min-w-0 flex-col gap-2.5">
            <div className="flex items-baseline justify-between gap-3">
                <h2 className="text-[15px] font-semibold">DNS health</h2>
                <span className="text-xs text-muted-foreground">
                    {checkedAt ? `Checked ${ago(checkedAt)}, and every 15 minutes` : 'Not checked yet'}
                </span>
            </div>
            {checks.length === 0 ? (
                <p className="text-[13px] text-muted-foreground">Recheck DNS to see which records are in place.</p>
            ) : (
                <RecordTable
                    head={
                        <>
                            <Th className="w-[110px]">Status</Th>
                            <Th className="w-[180px]">Record</Th>
                            <Th>What DNS answers</Th>
                        </>
                    }
                >
                    {checks.map((check) => (
                        <tr key={`${check.type}-${check.host}`} className="border-b last:border-b-0">
                            <Td>
                                <StatusMark tone={HEALTH[check.status].tone}>{HEALTH[check.status].word}</StatusMark>
                            </Td>
                            <Td>
                                <div className="flex flex-col gap-1">
                                    <span className="flex items-center gap-2 text-[13px] font-medium">
                                        <TypeTag type={check.type} />
                                        {PURPOSE_NAMES[check.purpose] ?? check.purpose}
                                    </span>
                                    <span className="font-mono text-xs break-all text-muted-foreground">
                                        {check.host}
                                    </span>
                                </div>
                            </Td>
                            <Td>
                                {check.status === 'mismatch' ? (
                                    <dl className="grid grid-cols-[72px_minmax(0,1fr)] gap-x-3 gap-y-1 text-[12.5px]">
                                        <dt className="text-muted-foreground">Expected</dt>
                                        <dd className="font-mono break-all">{check.expected}</dd>
                                        <dt className="text-muted-foreground">Found</dt>
                                        <dd className="font-mono break-all text-danger">{check.found}</dd>
                                        <dd className="col-start-2 pt-1 text-[13px]">{check.hint}</dd>
                                    </dl>
                                ) : (
                                    <div className="flex flex-col gap-1">
                                        <span className="line-clamp-2 font-mono text-[12.5px] break-all text-muted-foreground">
                                            {check.found ?? 'Nothing yet'}
                                        </span>
                                        {check.hint && (
                                            <p className="text-[12.5px] text-muted-foreground">{check.hint}</p>
                                        )}
                                    </div>
                                )}
                            </Td>
                        </tr>
                    ))}
                </RecordTable>
            )}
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
        <aside className="flex flex-col gap-4 border-t pt-4 lg:border-t-0 lg:border-l lg:pt-0 lg:pl-6">
            <div className="flex items-center justify-between">
                <h2 className="text-[15px] font-semibold">Signing key (DKIM)</h2>
                {rotating && <StatusPill tone="warn">Rotating</StatusPill>}
            </div>
            <dl className="flex flex-col gap-2 text-[13px]">
                <div className="flex flex-col">
                    <dt className="text-xs text-muted-foreground">Signing with</dt>
                    <dd>
                        {active ? (
                            <>
                                <span className="font-mono">{active.selector}</span>, RSA {active.bits}
                                {active.activatedAt && `, since ${day(active.activatedAt)}`}
                            </>
                        ) : (
                            'No key yet'
                        )}
                    </dd>
                </div>
                {next && (
                    <div className="flex flex-col">
                        <dt className="text-xs text-muted-foreground">Next key</dt>
                        <dd>
                            <span className="font-mono">{next.selector}</span>, RSA {next.bits}, made{' '}
                            {ago(next.createdAt)}
                        </dd>
                    </div>
                )}
                {retiring && (
                    <div className="flex flex-col">
                        <dt className="text-xs text-muted-foreground">Old key</dt>
                        <dd>
                            <span className="font-mono">{retiring.selector}</span>
                            {retiring.retireAt && `, removed on ${day(retiring.retireAt)}`}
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
                    <div className="flex flex-col gap-2">
                        <p className="text-[13px]">
                            Add this record at {dnsHost ?? 'your DNS host'}, and keep the old one until step 5.
                        </p>
                        <div className="flex items-center gap-2">
                            <TypeTag type="TXT" />
                            <span className="min-w-0 flex-1 font-mono text-[13px] font-medium break-all">
                                {next.record.host}
                            </span>
                            <CopyButton text={next.record.value} accessibleName="Copy the record value" />
                        </div>
                        <code className="max-h-28 overflow-auto rounded-md bg-muted px-2.5 py-2 font-mono text-xs leading-5 break-all">
                            {next.record.value}
                        </code>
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
        </aside>
    );
}

function DangerZone({
    name,
    base,
    aliases,
    mailboxes,
}: {
    name: string;
    base: string;
    aliases: number;
    mailboxes: number;
}) {
    const [typed, setTyped] = useState('');
    const [busy, setBusy] = useState(false);
    const { errors } = usePage<{ errors: Record<string, string> }>().props;

    return (
        <section className="flex flex-wrap items-center justify-between gap-4 border-t pt-5">
            <div className="flex flex-col gap-0.5">
                <h2 className="text-[15px] font-semibold">Delete this domain</h2>
                <p className="text-[13px] text-muted-foreground">
                    {mailboxes > 0
                        ? `It still has ${mailboxes} ${mailboxes === 1 ? 'mailbox' : 'mailboxes'}. Delete those first, from Mailboxes.`
                        : 'Removes it from the dashboard, and its signing keys and aliases from the mail server.'}
                </p>
            </div>
            <Dialog onOpenChange={() => setTyped('')}>
                <DialogTrigger asChild>
                    <Button variant="outline" disabled={mailboxes > 0}>
                        Delete domain
                    </Button>
                </DialogTrigger>
                <DialogContent>
                    <DialogHeader>
                        <DialogTitle>Delete {name}?</DialogTitle>
                        <DialogDescription>
                            The server stops signing mail for {name}
                            {aliases > 0 && ` and drops its ${aliases} ${aliases === 1 ? 'alias' : 'aliases'}`}. Its DNS
                            check history is deleted too. Your DNS records stay where they are; remove them at your DNS
                            host.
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
                        <FieldError message={errors.domain} />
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
                                router.delete(base, { preserveScroll: true, onFinish: () => setBusy(false) });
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
