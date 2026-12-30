// Scheduled backups (library settings `backup_schedule`, `backup_hour`, `backup_weekday`,
// `backup_keep`): the server keeps time in UTC; the page shows the hour here too.

/** The schedules offered (the server's `BACKUP_SCHEDULES`). */
export const SCHEDULES = [
  { value: "off", label: "Off" },
  { value: "daily", label: "Daily" },
  { value: "weekly", label: "Weekly" },
];

/** Monday first, as the server counts them (0 to 6). */
export const WEEKDAYS = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];

const two = (n: number) => String(n).padStart(2, "0");

/** `utcHour` as a label: its UTC time and, when it differs, the time here (`offset`: minutes east of UTC). */
export function hourLabel(utcHour: number, offset: number): string {
  const utc = `${two(utcHour)}:00 UTC`;
  if (offset === 0) return utc;
  const local = (((utcHour * 60 + offset) % 1440) + 1440) % 1440;
  return `${utc} (${two(Math.floor(local / 60))}:${two(local % 60)} here)`;
}

/** Minutes east of UTC in this browser now. */
export const localOffset = () => -new Date().getTimezoneOffset();
