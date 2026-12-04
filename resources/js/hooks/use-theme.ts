import { useCallback, useEffect, useSyncExternalStore } from 'react';

export type Theme = 'system' | 'light' | 'dark';

const STORAGE_KEY = 'theme';
const CHANGE_EVENT = 'stamba:theme';
const darkQuery = () => window.matchMedia('(prefers-color-scheme: dark)');

export function storedTheme(): Theme {
    const value = localStorage.getItem(STORAGE_KEY);

    return value === 'light' || value === 'dark' ? value : 'system';
}

export function resolveTheme(theme: Theme): 'light' | 'dark' {
    if (theme === 'system') {
        return darkQuery().matches ? 'dark' : 'light';
    }

    return theme;
}

/** Puts `.dark` on <html> when the chosen (or system) theme is dark. */
export function applyTheme(theme: Theme = storedTheme()) {
    document.documentElement.classList.toggle('dark', resolveTheme(theme) === 'dark');
}

function subscribe(onChange: () => void) {
    window.addEventListener(CHANGE_EVENT, onChange);
    window.addEventListener('storage', onChange);

    return () => {
        window.removeEventListener(CHANGE_EVENT, onChange);
        window.removeEventListener('storage', onChange);
    };
}

export function useTheme() {
    const theme = useSyncExternalStore(subscribe, storedTheme, () => 'system' as Theme);

    useEffect(() => {
        applyTheme(theme);
        if (theme !== 'system') {
            return;
        }

        const query = darkQuery();
        const follow = () => applyTheme('system');
        query.addEventListener('change', follow);

        return () => query.removeEventListener('change', follow);
    }, [theme]);

    const setTheme = useCallback((next: Theme) => {
        if (next === 'system') {
            localStorage.removeItem(STORAGE_KEY);
        } else {
            localStorage.setItem(STORAGE_KEY, next);
        }
        window.dispatchEvent(new Event(CHANGE_EVENT));
    }, []);

    return { theme, resolved: resolveTheme(theme), setTheme };
}
