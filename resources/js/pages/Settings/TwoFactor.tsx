import { Form, Link, usePage } from '@inertiajs/react';
import { useState } from 'react';

import { CopyButton } from '@/components/copy-button';
import { Button } from '@/components/ui/button';
import { Checkbox } from '@/components/ui/checkbox';
import { Input } from '@/components/ui/input';
import { Label } from '@/components/ui/label';
import AuthLayout, { CardHeading, FieldError } from '@/layouts/AuthLayout';

type Props =
    | { enabled: true; required: boolean; recoveryCodesLeft: number; recoveryCodesTotal: number }
    | { enabled: false; required: boolean; qrCodeSvg: string; setupKey: string };

export default function TwoFactor(props: Props) {
    const { recoveryCodes } = usePage().flash;

    if (Array.isArray(recoveryCodes) && recoveryCodes.every((code) => typeof code === 'string')) {
        return <RecoveryCodes codes={recoveryCodes} />;
    }

    if (props.enabled) {
        return <Enabled {...props} />;
    }

    return <Setup qrCodeSvg={props.qrCodeSvg} setupKey={props.setupKey} required={props.required} />;
}

type Change = 'codes' | 'off';

function Enabled({
    required,
    recoveryCodesLeft,
    recoveryCodesTotal,
}: {
    required: boolean;
    recoveryCodesLeft: number;
    recoveryCodesTotal: number;
}) {
    const [change, setChange] = useState<Change | null>(null);

    return (
        <AuthLayout title="Two-step sign-in">
            <CardHeading
                title="Two-step sign-in is on"
                description="Each sign-in asks for a code from your authenticator app."
            />
            <p className="text-[13px]">
                {recoveryCodesLeft} of {recoveryCodesTotal} recovery codes left.
                {recoveryCodesLeft <= 2 && ' Make new ones before you run out.'}
            </p>
            {change === null ? (
                <div className="flex flex-col gap-2">
                    <Button variant="outline" onClick={() => setChange('codes')}>
                        Make new recovery codes
                    </Button>
                    <Button variant="outline" onClick={() => setChange('off')}>
                        {required ? 'Move to a new phone' : 'Turn off two-step sign-in'}
                    </Button>
                    <Button asChild variant="ghost">
                        <Link href="/">Back to the dashboard</Link>
                    </Button>
                </div>
            ) : (
                <ConfirmChange change={change} required={required} onCancel={() => setChange(null)} />
            )}
        </AuthLayout>
    );
}

function ConfirmChange({ change, required, onCancel }: { change: Change; required: boolean; onCancel: () => void }) {
    const explanation =
        change === 'codes'
            ? 'Your old recovery codes stop working, and the new ones are shown once.'
            : required
              ? 'Admins must keep it on, so the next screen shows a new QR code to scan with the new phone. Codes from the old phone stop working.'
              : 'Sign-in then asks only for your password. You can turn it on again here.';

    return (
        <Form
            action={change === 'codes' ? '/settings/two-factor/recovery-codes' : '/settings/two-factor'}
            method={change === 'codes' ? 'post' : 'delete'}
            resetOnError
            className="flex flex-col gap-4"
        >
            {({ errors, processing }) => (
                <>
                    <p className="text-[13px] text-muted-foreground">{explanation}</p>
                    <div className="flex flex-col gap-1.5">
                        <Label htmlFor="code">Current code from the app</Label>
                        <Input
                            id="code"
                            name="code"
                            inputMode="numeric"
                            autoComplete="one-time-code"
                            placeholder="123 456"
                            required
                            autoFocus
                            className="text-center font-mono text-lg tracking-[0.3em]"
                            aria-invalid={errors.code ? true : undefined}
                        />
                    </div>
                    <FieldError message={errors.code} />
                    <div className="flex gap-2">
                        <Button type="button" variant="outline" onClick={onCancel}>
                            Cancel
                        </Button>
                        <Button type="submit" disabled={processing} className="flex-1">
                            {change === 'codes' ? 'Make new codes' : required ? 'Move to a new phone' : 'Turn off'}
                        </Button>
                    </div>
                </>
            )}
        </Form>
    );
}

function Setup({ qrCodeSvg, setupKey, required }: { qrCodeSvg: string; setupKey: string; required: boolean }) {
    return (
        <AuthLayout title="Turn on two-step sign-in">
            <CardHeading
                title="Turn on two-step sign-in"
                description={`${required ? 'Required for admins. ' : ''}Scan this with Google Authenticator, 1Password or Authy.`}
            />
            <div className="flex items-center gap-4">
                <div
                    role="img"
                    aria-label="QR code for your authenticator app"
                    className="size-[200px] flex-none rounded-lg border bg-white p-1 [&_svg]:size-full"
                    // The SVG is generated on our server from the secret; it never holds user input...
                    dangerouslySetInnerHTML={{ __html: qrCodeSvg }}
                />
                <div className="flex min-w-0 flex-col gap-1.5">
                    <span className="text-[12.5px] text-muted-foreground">Can't scan? Enter this key:</span>
                    <span className="font-mono text-[13px] break-all">{setupKey}</span>
                    <CopyButton text={setupKey.replaceAll(' ', '')} label="Copy key" />
                </div>
            </div>
            <Form action="/settings/two-factor" method="post" resetOnError className="flex flex-col gap-4">
                {({ errors, processing }) => (
                    <>
                        <div className="flex flex-col gap-1.5">
                            <Label htmlFor="code">Code from the app</Label>
                            <Input
                                id="code"
                                name="code"
                                inputMode="numeric"
                                autoComplete="one-time-code"
                                placeholder="123 456"
                                required
                                className="text-center font-mono text-lg tracking-[0.3em]"
                                aria-invalid={errors.code ? true : undefined}
                            />
                        </div>
                        <FieldError message={errors.code} />
                        <Button type="submit" disabled={processing}>
                            Confirm
                        </Button>
                        {!required && (
                            <Button asChild variant="ghost">
                                <Link href="/">Not now, back to the dashboard</Link>
                            </Button>
                        )}
                    </>
                )}
            </Form>
        </AuthLayout>
    );
}

function RecoveryCodes({ codes }: { codes: string[] }) {
    const [saved, setSaved] = useState(false);
    const text = codes.join('\n') + '\n';

    return (
        <AuthLayout title="Save your recovery codes">
            <CardHeading
                title="Save your recovery codes"
                description="Each works once if you lose your phone. They are shown only now."
            />
            <ul className="flex flex-col gap-1.5 rounded-lg border bg-secondary p-3.5">
                {codes.map((code) => (
                    <li key={code} className="font-mono text-[13px]">
                        {code}
                    </li>
                ))}
            </ul>
            <div className="flex gap-2">
                <CopyButton text={text} label="Copy" />
                <Button variant="outline" size="sm" asChild>
                    <a
                        href={`data:text/plain;charset=utf-8,${encodeURIComponent(text)}`}
                        download="stamba-recovery-codes.txt"
                    >
                        Download .txt
                    </a>
                </Button>
            </div>
            <div className="flex items-center gap-2">
                <Checkbox id="saved" checked={saved} onCheckedChange={(checked) => setSaved(checked === true)} />
                <Label htmlFor="saved" className="font-normal">
                    I've stored these somewhere safe
                </Label>
            </div>
            {saved ? (
                <Button asChild>
                    <Link href="/">Done</Link>
                </Button>
            ) : (
                <Button disabled>Done</Button>
            )}
        </AuthLayout>
    );
}
