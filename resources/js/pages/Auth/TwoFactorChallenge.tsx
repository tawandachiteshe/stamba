import { Form, Link } from '@inertiajs/react';
import { useState } from 'react';

import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import { Label } from '@/components/ui/label';
import AuthLayout, { CardHeading, FieldError } from '@/layouts/AuthLayout';

export default function TwoFactorChallenge() {
    const [usingRecoveryCode, setUsingRecoveryCode] = useState(false);

    return (
        <AuthLayout title="Enter your code">
            {usingRecoveryCode ? (
                <CardHeading
                    title="Use a recovery code"
                    description="Type one of the recovery codes you saved when you turned on two-step sign-in. Each works once."
                />
            ) : (
                <CardHeading
                    title="Enter your code"
                    description="Open your authenticator app and type the 6-digit code for Stamba."
                />
            )}
            <Form action="/two-factor" method="post" resetOnError className="flex flex-col gap-4">
                {({ errors, processing }) => (
                    <>
                        {usingRecoveryCode ? (
                            <div className="flex flex-col gap-1.5">
                                <Label htmlFor="recovery_code">Recovery code</Label>
                                <Input
                                    key="recovery_code"
                                    id="recovery_code"
                                    name="recovery_code"
                                    autoComplete="off"
                                    autoFocus
                                    required
                                    className="font-mono"
                                    aria-invalid={errors.recovery_code ? true : undefined}
                                />
                            </div>
                        ) : (
                            <div className="flex flex-col gap-1.5">
                                <Label htmlFor="code">Code</Label>
                                <Input
                                    key="code"
                                    id="code"
                                    name="code"
                                    inputMode="numeric"
                                    autoComplete="one-time-code"
                                    placeholder="123 456"
                                    autoFocus
                                    required
                                    className="h-12 text-center font-mono text-xl tracking-[0.3em]"
                                    aria-invalid={errors.code ? true : undefined}
                                />
                            </div>
                        )}
                        <FieldError message={usingRecoveryCode ? errors.recovery_code : errors.code} />
                        <Button type="submit" disabled={processing}>
                            Verify
                        </Button>
                    </>
                )}
            </Form>
            <div className="flex justify-between text-[13px] text-muted-foreground">
                <button
                    type="button"
                    className="hover:underline"
                    onClick={() => setUsingRecoveryCode(!usingRecoveryCode)}
                >
                    {usingRecoveryCode ? 'Use your authenticator app' : 'Use a recovery code'}
                </button>
                <Link href="/login" className="hover:underline">
                    Back
                </Link>
            </div>
        </AuthLayout>
    );
}
