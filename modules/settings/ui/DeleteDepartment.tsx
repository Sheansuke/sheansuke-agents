import React, {useEffect, useRef, useState} from "react";
import {createPortal} from "react-dom";
import {departmentDeletePreview, type DepartmentDeletePreview} from "../../../web/transport";
import type {Language} from "../../../web/types";
import styles from "./DeleteDepartment.module.css";

export function DeleteDepartmentDialog({id, language, onClose, onDelete}: {
  id: string;
  language: Language;
  onClose: () => void;
  onDelete: (mode: "lobby" | "delete") => Promise<boolean>;
}) {
  const es = language === "es";
  const dialog = useRef<HTMLDialogElement>(null);
  const cancel = useRef<HTMLButtonElement>(null);
  const [preview, setPreview] = useState<DepartmentDeletePreview | null>(null);
  const [mode, setMode] = useState<"lobby" | "delete">("lobby");
  const [typed, setTyped] = useState("");
  const [error, setError] = useState("");
  const [working, setWorking] = useState(false);

  useEffect(() => {
    const element = dialog.current;
    if (element && !element.open) element.showModal();
    cancel.current?.focus();
    let alive = true;
    setPreview(null);
    setError("");
    setTyped("");
    departmentDeletePreview(id).then(p => {
      if (alive) setPreview(p);
    }).catch(() => {
      if (alive) setError(es ? "No se pudo revisar el departamento." : "Could not inspect the department.");
    });
    return () => { alive = false; };
  }, [id, es]);

  const blocked = !preview || preview.lastDepartment || preview.busy ||
    (mode === "lobby" && preview.lobbyConflicts.length > 0);

  async function submit(e: React.FormEvent) {
    e.preventDefault();
    if (blocked || !preview || typed !== preview.name || working) return;
    setWorking(true);
    setError("");
    try {
      if (await onDelete(mode)) { onClose(); return; }
      setError(es ? "No se pudo eliminar. Revisa la actividad y vuelve a intentarlo." : "Deletion failed. Check activity and try again.");
    } catch {
      setError(es ? "No se pudo eliminar el departamento." : "Could not delete the department.");
    } finally {
      setWorking(false);
    }
  }

  return createPortal(
    <dialog ref={dialog} className={styles.dialog} aria-labelledby="delete-department-title"
      onCancel={e => { e.preventDefault(); if (!working) onClose(); }}>
      <form className={styles.body} onSubmit={e => void submit(e)}>
        <header className={styles.header}>
          <h2 className={styles.title} id="delete-department-title">{es ? "Eliminar departamento" : "Delete department"}</h2>
          {preview && <p className={styles.summary}><strong>{preview.name}</strong> · {preview.agents} {es ? "agentes" : "agents"} · {preview.conversations} {es ? "conversaciones" : "conversations"}</p>}
        </header>
        {preview && <>
          <fieldset className={styles.choices} disabled={working}>
            <legend className={styles.legend}>{es ? "Qué hacer con los agentes" : "What to do with agents"}</legend>
            <label className={styles.choice}>
              <input type="radio" name="department-delete-mode" checked={mode === "lobby"}
                onChange={() => { setMode("lobby"); setTyped(""); }} />
              <span className={styles.choiceText}>
                <strong>{es ? "Mover al lobby" : "Move to lobby"}</strong>
                <small>{es ? "Conserva los agentes y sus chats privados. Se eliminan los chats compartidos, tareas y configuración." : "Keeps agents and their private chats. Shared chats, tasks and department settings are removed."}</small>
              </span>
            </label>
            <label className={styles.choice}>
              <input type="radio" name="department-delete-mode" checked={mode === "delete"}
                onChange={() => { setMode("delete"); setTyped(""); }} />
              <span className={styles.choiceText}>
                <strong>{es ? "Eliminar también los agentes" : "Delete agents too"}</strong>
                <small>{es ? "Se eliminan los agentes, sus chats privados y los datos del departamento. Las carpetas propias van a la papelera." : "Removes agents, their private chats and department data. Owned folders move to the trash."}</small>
              </span>
            </label>
          </fieldset>
          <p className={styles.hint}>{es ? "Las carpetas externas vinculadas se conservan." : "Linked external folders are kept."}</p>
          {preview.lastDepartment && <p className={styles.notice} role="alert">{es ? "Debe quedar al menos un departamento." : "At least one department must remain."}</p>}
          {preview.busy && <p className={styles.notice} role="alert">{es ? "Espera a que termine la actividad pendiente." : "Wait for pending activity to finish."}</p>}
          {mode === "lobby" && preview.lobbyConflicts.length > 0 && <p className={styles.notice} role="alert">{es ? "Nombres duplicados en el lobby" : "Duplicate lobby names"} · {preview.lobbyConflicts.join(", ")}</p>}
          <div className={styles.confirm}>
            <label htmlFor="delete-department-name">{es ? `Escribe ${preview.name} para confirmar` : `Type ${preview.name} to confirm`}</label>
            <input id="delete-department-name" type="text" value={typed} placeholder={preview.name} disabled={working || blocked}
              onChange={e => setTyped(e.target.value)} autoComplete="off" spellCheck={false} />
          </div>
        </>}
        {!preview && !error && <p role="status">{es ? "Cargando…" : "Loading…"}</p>}
        {error && <p className={styles.notice} role="alert">{error}</p>}
        <div className={styles.actions}>
          <button ref={cancel} type="button" className="alt" disabled={working} onClick={onClose}>{es ? "Cancelar" : "Cancel"}</button>
          <button type="submit" className="danger" disabled={blocked || typed !== preview?.name || working}>
            {working ? (es ? "Eliminando…" : "Deleting…") : (es ? "Eliminar departamento" : "Delete department")}
          </button>
        </div>
      </form>
    </dialog>, document.body
  );
}
