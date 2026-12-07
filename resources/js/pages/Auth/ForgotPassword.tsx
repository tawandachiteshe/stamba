import { Form, Link, usePage } from '@inertiajs/react';

import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import { Label } from '@/components/ui/label';
import AuthLayout, { CardHeading, FieldError } from '@/layouts/AuthLayout';

export default function ForgotPassword({ canEmail }: { canEmail: boolean }) {
    const status = usePage<{ status: string | null }>().props.status;

    if (!canEmail) {
        return (
            <AuthLayout title="Forgot password">
                <CardHeading
                    title="Ask an admin to reset it"
                    description="This dashboard can't send email yet, so it can't send you a reset link. An admin can make one for you in Settings › People."
                />
                <Button asChild variant="outline">
                    <Link href="/login">Back to sign in</Link>
                </Button>
            </AuthLayout>
        );
    }

    return (
        <AuthLayout title="Forgot password">
            <CardHeading
                title="Reset your password"
                description="Enter the email you sign in with. We'll send a link to choose a new password."
            />
            {status ? (
                <p role="status" className="rounded-md border bg-secondary px-3 py-2.5 text-[13px]">
                    {status}
                </p>
            ) : (
                <Form action="/forgot-password" method="post" className="flex flex-col gap-4">
                    {({ errors, processing }) => (
                        <>
                            <div className="flex flex-col gap-1.5">
                                <Label htmlFor="email">Email</Label>
                                <Input
                                    id="email"
                                    name="email"
                                    type="email"
                                    autoComplete="username"
                                    required
                                    autoFocus
                                    className="font-mono"
                                    aria-invalid={errors.email ? true : undefined}
                                />
                            </div>
                            <FieldError message={errors.email} />
                            <Button type="submit" disabled={processing}>
                                Send reset link
                            </Button>
                        </>
                    )}
                </Form>
            )}
            <Button asChild variant="ghost">
                <Link href="/login">Back to sign in</Link>
            </Button>
        </AuthLayout>
    );
}
