import styles from "./inbox-entry.module.css";

export function InboxEntry({ context, mode, href }: { context: string; mode: string | null; href: string }) {
  return (
    <section className={styles.entry}>
      <p className={styles.context}>
        {context}
        {mode ? <span className={styles.mode}> · {mode}</span> : null}
      </p>
      <p className={styles.action}>
        <a className={styles.link} href={href}>
          Open my inbox
        </a>
      </p>
    </section>
  );
}
