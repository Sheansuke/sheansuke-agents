import React, {createContext, useCallback, useContext, useEffect, useRef, useState} from "react";
import type {Language} from "../../../web/types";
import {backgroundPollAllowed} from "../../notifications";
import {applyMigrationPreview, discardMigrationDepartment, dismissMigrationPreview, migrationPreviews} from "./api";
import {migrationCopy} from "./copy";
import {MigrationCard, type ApplyRequest} from "./MigrationCard";
import type {MigrationPreview} from "./types";
import styles from "./Migration.module.css";

const ReviewContext = createContext<{count: number; open: () => void} | null>(null);

export function MigrationPreviews({language}: {language: Language}) {
  const review = useContext(ReviewContext);
  if (!review?.count) return null;
  return <button type="button" onClick={review.open}>
    {migrationCopy(language).title} ({review.count})
  </button>;
}

export function MigrationReview({language, children}: React.PropsWithChildren<{language: Language}>) {
  const c = migrationCopy(language);
  const es = language === "es";
  const dialog = useRef<HTMLDialogElement>(null);
  const [list, setList] = useState<MigrationPreview[]>([]);
  const [seen, setSeen] = useState<string[]>([]);
  const [busy, setBusy] = useState<string | null>(null);
  const [failed, setFailed] = useState(false);
  const [applying, setApplying] = useState<string | null>(null);
  const [errors, setErrors] = useState<Record<string, string>>({});
  const generation = useRef(0);
  const refresh = useCallback(async () => {
    const current = ++generation.current;
    try {
      const result = await migrationPreviews();
      if (generation.current === current) {
        setList(result.previews);
        setFailed(false);
      }
    } catch {
      if (generation.current === current) setFailed(true);
    }
  }, []);
  useEffect(() => {
    function poll() {
      if (document.visibilityState === "visible" && backgroundPollAllowed()) void refresh();
    }
    void refresh();
    const timer = window.setInterval(poll, 5000);
    document.addEventListener("visibilitychange", poll);
    return () => {
      generation.current++;
      window.clearInterval(timer);
      document.removeEventListener("visibilitychange", poll);
    };
  }, [refresh]);
  const pending = list.find(p => !seen.includes(p.id));
  function open() {
    dialog.current?.showModal();
  }
  async function dismiss(id: string) {
    setBusy(id);
    try {
      await dismissMigrationPreview(id);
      await refresh();
    } catch {
      setFailed(true);
    } finally {
      setBusy(null);
    }
  }
  async function discard(id: string) {
    setBusy(id);
    setErrors(e => ({...e, [id]: ""}));
    try {
      await discardMigrationDepartment(id);
    } catch (e) {
      const code = String(e instanceof Error ? e.message : e).replace(/^Error:\s*/, "").match(/migration\.([A-Za-z]+)/)?.[1] ?? "generic";
      setErrors(all => ({...all, [id]: c.errors[code] ?? c.errors.generic}));
    } finally {
      setBusy(null);
      await refresh();
    }
  }
  async function apply(id: string, r: ApplyRequest) {
    setApplying(id);
    setErrors(e => ({...e, [id]: ""}));
    try {
      await applyMigrationPreview(id, r.selected, r.confirmed, r.acceptIncomplete);
    } catch (e) {
      const code = String(e instanceof Error ? e.message : e).replace(/^Error:\s*/, "").match(/migration\.([A-Za-z]+)/)?.[1] ?? "generic";
      setErrors(all => ({...all, [id]: c.errors[code] ?? c.errors.generic}));
    } finally {
      setApplying(null);
      await refresh();
    }
  }
  return <ReviewContext.Provider value={{count: list.length, open}}>
    {children}
    {list.length > 0 && <aside className={styles.launcher}>
      {pending && <span role="status">{es ? "Migración propuesta por" : "Migration proposed by"} {pending.tokenName}</span>}
      <button type="button" onClick={open}>{es ? "Revisar migración" : "Review migration"} ({list.length})</button>
    </aside>}
    <dialog className={styles.review} ref={dialog} aria-labelledby="migration-review-title"
      onClose={() => setSeen(list.map(p => p.id))}>
      <header className={styles.reviewHeader}>
        <h2 id="migration-review-title">{c.title}</h2>
        <button type="button" onClick={() => dialog.current?.close()}>{es ? "Cerrar" : "Close"}</button>
      </header>
      <div className={styles.reviewBody}>
        {failed && <p role="alert">{c.loadFailed}</p>}
        {list.length === 0 && <p>{c.empty}</p>}
        <ul className={styles.list}>{list.map(p => <MigrationCard key={p.id} preview={p} busy={busy === p.id || applying === p.id} applying={applying === p.id} error={errors[p.id] ?? ""}
          onApply={r => void apply(p.id, r)} onDismiss={() => void dismiss(p.id)} onDiscard={() => void discard(p.id)} c={c}/>)}</ul>
      </div>
    </dialog>
  </ReviewContext.Provider>;
}
