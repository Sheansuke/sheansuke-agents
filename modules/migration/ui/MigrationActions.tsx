import React from "react";
import styles from "./Migration.module.css";
import type {MigrationCopy} from "./copy";

/** Sticky footer: one Apply (disabled in this version, with the reason) and Dismiss. */
export function MigrationActions({count,blockers,busy,onDismiss,c}:{count:number;blockers:string[];busy:boolean;onDismiss:()=>void;c:MigrationCopy}){
  return <div className={styles.footer}>
    <p id="mig-apply-why">{c.applyLater} {blockers.map(b=>c.blockers[b]).filter(Boolean).join(" ")} {c.footerNote}</p>
    <button type="button" disabled={busy} onClick={onDismiss}>{busy?c.dismissing:c.dismiss}</button>
    <button type="button" className={styles.primary} disabled aria-describedby="mig-apply-why">{c.apply(count)}</button>
  </div>;
}
