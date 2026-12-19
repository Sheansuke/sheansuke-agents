import React from "react";
import styles from "./Migration.module.css";
import type {MigrationCopy} from "./copy";

/** Sticky footer: the single Apply (with the reason when it cannot be pressed) and Dismiss. */
export function MigrationActions({count,blockers,busy,applying,error,onApply,onDismiss,c}:{count:number;blockers:string[];busy:boolean;applying:boolean;error:string;onApply:()=>void;onDismiss:()=>void;c:MigrationCopy}){
  const why=blockers.map(b=>c.blockers[b]).filter(Boolean).join(" ");
  return <div className={styles.footer}>
    <p id="mig-apply-why" role={error?"alert":undefined} className={error?styles.error:undefined}>{error||why||c.footerNote}</p>
    <button type="button" disabled={busy} onClick={onDismiss}>{busy&&!applying?c.dismissing:c.dismiss}</button>
    <button type="button" className={styles.primary} disabled={busy||blockers.length>0} aria-describedby="mig-apply-why" onClick={onApply}>{applying?c.applying:c.apply(count)}</button>
  </div>;
}
