"use client";

import { ChevronRight } from "lucide-react";
import { useEffect, useState } from "react";
import { holdingFetch } from "@erpx/platform-contracts/holding-fetch";
import { Button } from "@erpx/platform-ui/components/button";
import { PersonAvatar } from "@erpx/platform-ui/components/person-avatar";
import type { DeviceAccount, DeviceAccounts } from "@erpx/identity-access-ui/lib/device-accounts";
import styles from "./device-account-login-choices.module.css";

async function load() {
  let response = await holdingFetch("/api/v1/account/device-accounts", { cache: "no-store" });
  let body = await response.json();
  if (!response.ok || !body.data) throw Error("Could not verify saved accounts.");
  if (!body.data.initialized) {
    response = await holdingFetch("/api/v1/account/device-accounts/initialize", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ revision: body.data.revision }),
    });
    body = await response.json();
    if (!response.ok || !body.data) throw Error("Could not verify saved accounts.");
  }
  return body.data as DeviceAccounts;
}

/** An expired active Account cookie must not hide other proven device sessions. */
export function DeviceAccountLoginChoices({ next }: { next: string }) {
  const [state, setState] = useState<DeviceAccounts | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [unverified, setUnverified] = useState(false);

  useEffect(() => {
    let active = true;
    void load().then((accounts) => {
      if (active) setState(accounts);
    }).catch(() => {
      // Ordinary sign-in remains usable when device discovery is unavailable.
    });
    return () => { active = false; };
  }, []);

  if (!state?.accounts.length) return null;
  const revision = state.revision;

  async function selectAccount(account: DeviceAccount) {
    setBusy(true);
    setError("");
    try {
      const response = await holdingFetch("/api/v1/account/device-accounts/active", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ handle: account.handle, revision }),
      });
      const body = await response.json();
      if (!response.ok) throw Error(body.error?.message ?? "This saved account is unavailable. Sign in again.");
      const destination = new URL(next, window.location.origin);
      if (destination.origin !== window.location.origin) throw Error("Open sign-in from your app.");
      window.location.assign(destination.href);
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : "Could not select account.");
      try {
        setState(await load());
      } catch {
        setUnverified(true);
      }
      setBusy(false);
    }
  }

  async function checkAccountStatus() {
    setBusy(true);
    try {
      setState(await load());
      setUnverified(false);
      setError("");
    } catch {
      setError("Check your connection and verify the account change before retrying.");
    } finally {
      setBusy(false);
    }
  }

  return (
    <section aria-label="Saved accounts" className={styles.section}>
      <h2>Continue with a saved account</h2>
      {state.accounts.map((account) => (
        <Button
          appearance="standard"
          variant="secondary"
          key={account.handle}
          className={styles.account}
          disabled={busy || unverified}
          onClick={() => selectAccount(account)}
        >
          <PersonAvatar name={account.name} identity={account.email} small />
          <span className={styles.identity}>
            <strong>{account.name}</strong>
            <small>{account.email}</small>
          </span>
          <ChevronRight size={16} aria-hidden="true" />
        </Button>
      ))}
      {error && <p role="alert">{error}</p>}
      {unverified && (
        <Button appearance="standard" disabled={busy} onClick={checkAccountStatus}>Check account status</Button>
      )}
    </section>
  );
}
