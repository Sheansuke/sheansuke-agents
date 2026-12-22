import React from "react";
import styles from "./SectionTabs.module.css";

export const tabStrip=styles.strip;
const paths={
  chat:"M3 4h18v13H9l-6 4zM7 9h10M7 13h6",
  agent:"M8 8a4 4 0 1 0 8 0 4 4 0 1 0-8 0M4 21a8 7 0 0 1 16 0",
  summary:"M5 3h14v18H5zM8 8h8M8 12h8M8 16h5",
  changes:"M4 4h16v16H4zM7 9h6M10 6v6M11 16h6",
  impact:"M3 9h6v6H3zM15 3h6v6h-6zM15 15h6v6h-6zM9 12h3V6h3M12 12v6h3",
  delivery:"M6 3a3 3 0 1 0 .01 0M6 15a3 3 0 1 0 .01 0M18 3a3 3 0 1 0 .01 0M6 9v6M18 9q0 5-8 5H6",
  acceptance:"M4 4h16v16H4zM8 12l3 3 6-7",
  execution:"M6 3v18l14-9z",
  overview:"M3 3h7v7H3zM14 3h7v7h-7zM3 14h7v7H3zM14 14h7v7h-7z",
  providers:"M3 4h18v6H3zM3 14h18v6H3zM6 7h2M6 17h2",
  inbox:"M3 14l3-10h12l3 10v6H3zM3 14h6l1 2h4l1-2h6",
  attention:"M12 3 2 21h20zM12 9v5M12 17v.1",
  done:"M4 12l5 5L20 6",
  closed:"M5 5l14 14M5 19 19 5",
};
export function TabIcon({name}:{name:string}){
  const path=paths[name as keyof typeof paths];
  return path?<svg aria-hidden="true" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round"><path d={path}/></svg>:null;
}
