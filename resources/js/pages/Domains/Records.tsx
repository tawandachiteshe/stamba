import { Link } from '@inertiajs/react';
import { Download } from 'lucide-react';

import { CopyButton } from '@/components/copy-button';
import { DomainSteps } from '@/components/domain-steps';
import { Button } from '@/components/ui/button';
import AppLayout from '@/layouts/AppLayout';

type Purpose = 'mx' | 'spf' | 'dkim' | 'dmarc' | 'autoconfig' | 'autodiscover' | 'caldav' | 'carddav';

interface DnsRecord {
    type: 'MX' | 'TXT' | 'CNAME' | 'SRV';
    purpose: Purpose;
    host: string;
    fqdn: string;
    ttl: number;
    value: string;
    required: boolean;
}

interface Props {
    domain: string;
    records: DnsRecord[];
    reverseDns: { publicIp: string | null; hostname: string; provider: string | null } | null;
}

const GROUPS: { title: string; lede: string; purposes: Purpose[] }[] = [
    {
        title: 'Receive mail',
        lede: 'Tells the rest of the internet where to deliver mail for this domain.',
        purposes: ['mx'],
    },
    {
        title: 'Prove mail is really from you',
        lede: 'Without these three, Gmail and Outlook will send this domain to spam or reject it.',
        purposes: ['spf', 'dkim', 'dmarc'],
    },
    {
        title: 'Help apps find their settings',
        lede: 'Lets Thunderbird, Outlook, iOS and DAVx5 fill in server details from just an email address and password.',
        purposes: ['autoconfig', 'autodiscover', 'caldav', 'carddav'],
    },
];

function why(record: DnsRecord, domain: string): string {
    switch (record.purpose) {
        case 'mx':
            return `Mail for anyone@${domain} goes to your server. The 10 is a priority; with one server it can be any number.`;
        case 'spf':
            return `SPF: only the servers in your MX record may send as ${domain}. The -all tells receivers to reject anything else.`;
        case 'dkim':
            return `DKIM: your server signs every outgoing message with a private key; this public key lets receivers check the signature. Selector: ${record.host.split('.')[0]}. Key: RSA 2048.`;
        case 'dmarc':
            return 'DMARC: what receivers should do when SPF or DKIM fail, and where to send daily reports. Start at p=none, then move to quarantine once two weeks of reports are clean.';
        case 'autoconfig':
            return 'Thunderbird and most Android mail apps fetch IMAP and SMTP settings from here.';
        case 'autodiscover':
            return 'Outlook and Apple Mail look here for the same settings.';
        case 'caldav':
            return 'Calendar apps find the CalDAV server (Radicale) over HTTPS on port 443.';
        case 'carddav':
            return 'Contacts apps find the CardDAV server the same way.';
    }
}

export default function DomainRecords({ domain, records, reverseDns }: Props) {
    const all = records.map((r) => `${r.fqdn}\t${r.ttl}\tIN\t${r.type}\t${r.value}`).join('\n');

    return (
        <AppLayout title={`DNS records for ${domain}`} width="form">
            <div className="flex flex-col gap-6">
                <div className="flex flex-col gap-1.5">
                    <Link href="/domains" className="text-[13px] text-muted-foreground hover:underline">
                        Domains
                    </Link>
                    <h1 className="text-[22px] leading-7 font-semibold tracking-[-0.01em]">
                        Add <span className="font-mono font-medium">{domain}</span>
                    </h1>
                </div>
                <DomainSteps current={2} />
                <div className="flex flex-wrap items-start justify-between gap-4 rounded-lg border bg-card p-4">
                    <div className="flex flex-[1_1_420px] flex-col gap-1">
                        <p className="font-medium">
                            Add these {records.length} records where {domain}'s DNS is hosted.
                        </p>
                        <p className="text-muted-foreground">
                            If your DNS host has a proxy switch (Cloudflare's orange cloud), turn it off for the CNAME
                            records. Nothing is switched on until the verify step sees every record.
                        </p>
                    </div>
                    <div className="flex gap-2">
                        <CopyButton text={all} label="Copy all" icon className="h-9 px-3.5 text-sm" />
                        <Button variant="outline" asChild>
                            <a href={`/domains/${domain}/records/zone`} download>
                                <Download aria-hidden />
                                Zone file
                            </a>
                        </Button>
                    </div>
                </div>
                {GROUPS.map((group) => {
                    const inGroup = records.filter((r) => group.purposes.includes(r.purpose));
                    if (inGroup.length === 0) {
                        return null;
                    }

                    return (
                        <section key={group.title} className="flex flex-col gap-2.5">
                            <div className="flex flex-col gap-0.5">
                                <h2 className="text-[15px] font-semibold">{group.title}</h2>
                                <p className="text-[13px] text-muted-foreground">{group.lede}</p>
                            </div>
                            <div className="rounded-lg border bg-card">
                                {inGroup.map((record) => (
                                    <div
                                        key={`${record.type}-${record.host}`}
                                        className="flex flex-col gap-2 border-b px-4 py-3.5 last:border-b-0"
                                    >
                                        <div className="flex flex-wrap items-center gap-3">
                                            <span className="inline-flex h-[22px] min-w-[52px] items-center justify-center rounded-[5px] border border-input font-mono text-xs font-medium">
                                                {record.type}
                                            </span>
                                            <span className="font-mono text-[13px] font-medium">{record.host}</span>
                                            <span className="font-mono text-xs text-muted-foreground">
                                                {record.fqdn}
                                            </span>
                                            <span className="ml-auto flex items-center gap-3">
                                                <span className="font-mono text-xs text-muted-foreground">
                                                    TTL {record.ttl}
                                                </span>
                                                <CopyButton
                                                    text={record.value}
                                                    label="Copy"
                                                    icon
                                                    accessibleName={`Copy ${record.type} value for ${record.host}`}
                                                />
                                            </span>
                                        </div>
                                        <div className="rounded-md border bg-muted px-2.5 py-2 font-mono text-[13px] leading-5 break-all whitespace-pre-wrap">
                                            {record.value}
                                        </div>
                                        <p className="text-[13px] text-muted-foreground">{why(record, domain)}</p>
                                    </div>
                                ))}
                            </div>
                        </section>
                    );
                })}
                {reverseDns?.publicIp && (
                    <div className="flex flex-col gap-1 rounded-lg border border-dashed border-input px-4 py-3.5">
                        <p className="text-[13px] font-medium">Set once per server, not per domain</p>
                        <p className="text-[13px] text-muted-foreground">
                            Reverse DNS (PTR) for <span className="font-mono">{reverseDns.publicIp}</span> →{' '}
                            <span className="font-mono">{reverseDns.hostname}</span> is set
                            {reverseDns.provider ? ` in the ${reverseDns.provider} console` : ' with your server host'}.
                            Nothing to add here.
                        </p>
                    </div>
                )}
                <div className="flex justify-between gap-2 border-t pt-4">
                    <Button variant="outline" asChild>
                        <Link href="/domains">Back to domains</Link>
                    </Button>
                    <Button asChild>
                        <Link href={`/domains/${domain}/verify`}>I've added them, verify</Link>
                    </Button>
                </div>
            </div>
        </AppLayout>
    );
}
