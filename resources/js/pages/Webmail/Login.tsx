import { Form, usePage } from '@inertiajs/react';

import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import { Label } from '@/components/ui/label';
import AuthLayout, { CardHeading, FieldError } from '@/layouts/AuthLayout';

export default function Login() {
    const status = usePage<{ status: string | null }>().props.status;

    return (
        <AuthLayout title="Sign in to your mail" footer="Forgot your password? Ask whoever set up your mailbox.">
            <CardHeading title="Read your mail" description="Use your email address and mailbox password." />
            {status && (
                <p role="status" className="rounded-md border bg-secondary px-3 py-2.5 text-[13px]">
                    {status}
                </p>
            )}
            <Form action="/login" method="post" resetOnError={['password']} className="flex flex-col gap-4">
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
                                aria-invalid={errors.email ? true : undefined}
                            />
                        </div>
                        <div className="flex flex-col gap-1.5">
                            <Label htmlFor="password">Password</Label>
                            <Input
                                id="password"
                                name="password"
                                type="password"
                                autoComplete="current-password"
                                required
                            />
                        </div>
                        <FieldError message={errors.email ?? errors.password} />
                        <Button type="submit" disabled={processing}>
                            {processing ? 'Signing in' : 'Sign in'}
                        </Button>
                    </>
                )}
            </Form>
        </AuthLayout>
    );
}
