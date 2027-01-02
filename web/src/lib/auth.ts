import { useCallback, useEffect, useState } from "react";
import type { AuthDevices, AuthUser } from "../../shared/types";
import { api } from "./api";

export type AuthSession = {
  /** True until the first `/api/auth/me` answers, so the gate never flashes. */
  checking: boolean;
  authenticated: boolean;
  user: AuthUser | null;
  devices: AuthDevices | null;
};

const signedOut: AuthSession = {
  checking: false,
  authenticated: false,
  user: null,
  devices: null,
};

/**
 * The account gate. The engine is the only source of truth: a session lives in
 * `subscription.db`, so a fresh launch asks it rather than trusting localStorage.
 */
export function useAuth() {
  const [session, setSession] = useState<AuthSession>({ ...signedOut, checking: true });

  const refresh = useCallback(async () => {
    try {
      const me = await api.authMe();
      setSession({
        checking: false,
        authenticated: me.authenticated,
        user: me.user,
        devices: me.devices,
      });
    } catch {
      // An unreachable engine must not read as "signed in".
      setSession(signedOut);
    }
  }, []);

  useEffect(() => {
    void refresh();
  }, [refresh]);

  const signIn = useCallback(
    async (email: string, password: string, replaceOldestDevice = false) => {
      const result = await api.authLogin(email, password, replaceOldestDevice);
      setSession({
        checking: false,
        authenticated: true,
        user: result.user,
        devices: result.devices,
      });
      return result;
    },
    [],
  );

  const signUp = useCallback(async (name: string, email: string, password: string) => {
    const result = await api.authRegister(name, email, password);
    setSession({
      checking: false,
      authenticated: true,
      user: result.user,
      devices: result.devices,
    });
    return result;
  }, []);

  const signOut = useCallback(async () => {
    try {
      await api.authLogout();
    } finally {
      setSession(signedOut);
    }
  }, []);

  return { ...session, refresh, signIn, signUp, signOut };
}
