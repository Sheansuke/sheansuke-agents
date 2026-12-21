import test from "node:test";
import assert from "node:assert/strict";
import {contractSupport,detectContracts,hunkText,parseDiff} from "./contractDiff.ts";

const diff=(...hunks:string[])=>"diff --git a/f b/f\n--- a/f\n+++ b/f\n"+hunks.join("\n")+"\n";
/** Sorted: the order of findings is by position, which mixes old and new line numbers. */
const summary=(path:string,text:string,basis:"diff"|"newFile"="diff")=>detectContracts(path,text,basis).map(f=>`${f.kind}:${f.change}:${f.symbol}`).sort();

test("a diff is split into hunks with the line numbers of both sides",()=>{
  const hunks=parseDiff(diff("@@ -10,3 +10,4 @@ export function a() {"," keep","-old","+new","+extra"," tail"));
  assert.equal(hunks.length,1);
  assert.equal(hunks[0].section,"export function a() {");
  assert.deepEqual(hunks[0].lines.map(l=>[l.type,l.oldNo,l.newNo]),[[" ",10,10],["-",11,null],["+",null,11],["+",null,12],[" ",12,13]]);
  assert.deepEqual(parseDiff("not a diff"),[]);
  assert.match(hunkText(diff("@@ -1,1 +1,1 @@","-a","+b"),0)??"",/^@@ -1,1 \+1,1 @@\n-a\n\+b$/);
  assert.equal(hunkText("",0),null);
});

test("only the file types it can read are analysed",()=>{
  assert.deepEqual(contractSupport("src/a.ts"),["exports","api"]);
  assert.deepEqual(contractSupport("src/main.rs"),["api"]);
  assert.deepEqual(contractSupport("db/x.sql"),["sql"]);
  assert.deepEqual(contractSupport("README.md"),[]);
  assert.deepEqual(detectContracts("README.md",diff("@@ -1 +1 @@","-export function a(){}","+export function b(){}")),[]);
});

test("an export that is added, removed or whose declaration line changes is a finding; a moved or untouched one is not",()=>{
  const text=diff("@@ -1,6 +1,6 @@",
    "-export function login(user: string): Session {",
    "+export function login(user: string, remember: boolean): Session {",
    "-export const OLD = 1;",
    "+export interface Token {",
    "-export function moved() {}",
    "+export function moved() {}",
    "+function notExported() {}");
  assert.deepEqual(summary("src/auth.ts",text),["exports:added:Token","exports:changed:login","exports:removed:OLD"]);
  const changed=detectContracts("src/auth.ts",text).find(f=>f.symbol==="login")!;
  assert.equal(changed.before,"export function login(user: string): Session {");
  assert.equal(changed.after,"export function login(user: string, remember: boolean): Session {");
  assert.equal(changed.lineSide,"new");
  assert.equal(changed.hunk,0);
  const removed=detectContracts("src/auth.ts",text).find(f=>f.symbol==="OLD")!;
  assert.deepEqual([removed.lineSide,removed.line],["old",2]);
});

test("re-exports and default exports are read by name",()=>{
  const text=diff("@@ -1,2 +1,2 @@","-export { a, b as c } from './x';","+export { a } from './x';","-export default makeApp;","+export default createApp;");
  assert.deepEqual(summary("src/index.ts",text),["exports:changed:a","exports:changed:default","exports:removed:c"]);
});

test("members of an exported interface are read only when its own line is inside the diff",()=>{
  const inside=diff("@@ -1,5 +1,6 @@",
    " export interface Session {",
    "   id: string;",
    "-  expires: number;",
    "+  expiresAt?: number;",
    "+  userId: string;",
    " }");
  assert.deepEqual(summary("src/session.ts",inside),["exports:added:Session.expiresAt","exports:added:Session.userId","exports:removed:Session.expires"]);
  const reworded=diff("@@ -1,4 +1,4 @@"," export interface Session {","-  id: string;","+  id: number;"," }");
  assert.deepEqual(summary("src/session.ts",reworded),["exports:changed:Session.id"]);
  // The container's line is not in the diff (only the section text names it): nothing is guessed.
  const far=diff("@@ -40,3 +40,3 @@ export interface Session {","   a: string;","-  b: string;","+  b: number;","   c: string;");
  assert.deepEqual(summary("src/session.ts",far),[]);
  // A line after the container closed, or a nested object, is not a member.
  const nested=diff("@@ -1,8 +1,8 @@"," export interface Session {","   id: string;","   nested: {","-    deep: string;","+    deep: number;","   };"," }","+const local = { id: 1 };");
  assert.deepEqual(summary("src/session.ts",nested),[]);
});

test("union members and enum members are members of their type",()=>{
  const union=diff("@@ -1,4 +1,4 @@"," export type Mode =","   | 'a'","-  | 'b'","+  | 'c'",";");
  assert.deepEqual(summary("src/mode.ts",union),["exports:added:Mode | 'c'","exports:removed:Mode | 'b'"]);
  const enums=diff("@@ -1,4 +1,4 @@"," export enum Level {","   Low = 1,","-  High = 2,","+  High = 3,"," }");
  assert.deepEqual(summary("src/level.ts",enums),["exports:changed:Level.High"]);
});

test("express and axum routes are findings by method and path; other calls are not",()=>{
  const express=diff("@@ -1,4 +1,4 @@","-app.get('/users', list);","+app.get('/users', listV2);","+router.post(`/login`, login);","-fetch('/api/x');","+const x = other.get('/not-a-route-owner');");
  assert.deepEqual(summary("server/routes.ts",express),["api:added:POST /login","api:changed:GET /users"]);
  const axum=diff("@@ -1,3 +1,3 @@",'-        .route("/api/tasks/{id}", get(task))','+        .route("/api/tasks/{id}", get(task).delete(drop))','+        .route("/api/new", post(create))');
  assert.deepEqual(summary("src/main.rs",axum),["api:added:ROUTE /api/new","api:changed:ROUTE /api/tasks/{id}"]);
});

test("SQL findings are statements and columns, never a claim that the file is a migration",()=>{
  const sql=diff("@@ -1,8 +1,9 @@",
    "-ALTER TABLE users ADD COLUMN nick TEXT;",
    "+ALTER TABLE users ADD COLUMN email TEXT;",
    "+drop index if exists users_nick;",
    " CREATE TABLE sessions (",
    "   id TEXT PRIMARY KEY,",
    "+  user_id TEXT NOT NULL,",
    "+  PRIMARY KEY (id),",
    " );");
  const found=summary("db/schema.sql",sql);
  assert.deepEqual(found,["sql:added:ALTER TABLE users ADD COLUMN email TEXT","sql:added:drop index if exists users_nick","sql:added:sessions.user_id","sql:removed:ALTER TABLE users ADD COLUMN nick TEXT"].sort());
  const created=diff("@@ -1,1 +1,1 @@","-CREATE TABLE users (","+CREATE TABLE IF NOT EXISTS users (");
  assert.deepEqual(summary("db/a.sql",created),["sql:changed:CREATE TABLE IF NOT EXISTS users"]);
  assert.deepEqual(summary("src/a.ts",diff("@@ -1 +1 @@","-ALTER TABLE a ADD COLUMN b;","+ALTER TABLE a ADD COLUMN c;")),[],"SQL text inside a TypeScript file is not read as SQL");
});

test("a new file is all added and says nothing was compared",()=>{
  const text="--- /dev/null\n+++ b/src/new.ts\n@@ -0,0 +1,3 @@\n+export const a = 1;\n+export function b() {}\n+const hidden = 2;\n";
  const found=detectContracts("src/new.ts",text,"newFile");
  assert.deepEqual(found.map(f=>[f.symbol,f.change,f.basis,f.line]),[["a","added","newFile",1],["b","added","newFile",2]]);
});

test("duplicate names stay separate findings with distinct ids",()=>{
  const text=diff("@@ -1,2 +1,4 @@","+export function f(a: string): void;","+export function f(a: number): void;");
  const ids=detectContracts("src/o.ts",text).map(f=>f.id);
  assert.equal(new Set(ids).size,2);
});
