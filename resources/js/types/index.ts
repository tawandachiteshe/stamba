export type Role = 'admin' | 'domain_owner';

export interface SignedInUser {
    name: string;
    email: string;
    role: Role;
    twoFactorEnabled: boolean;
}

/** Props every page receives from HandleInertiaRequests::share. */
export interface SharedProps {
    [key: string]: unknown;
    name: string;
    user: SignedInUser | null;
}
