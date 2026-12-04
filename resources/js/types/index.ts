export type Role = 'admin' | 'domain_owner';

export interface SignedInUser {
    name: string;
    email: string;
    role: Role;
    twoFactorEnabled: boolean;
}

export interface ServerSummary {
    hostname: string;
    publicIp: string | null;
    provider: string | null;
}

/** Props every page receives from HandleInertiaRequests::share. */
export interface SharedProps {
    [key: string]: unknown;
    name: string;
    user: SignedInUser | null;
    /** Admins only. */
    server: ServerSummary | null;
    /** Domain owners only: the domains they manage. */
    ownedDomains: string[];
}
