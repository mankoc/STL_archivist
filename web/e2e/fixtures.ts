// The e2e suite's account and archives: stored ZIPs written here (no zip library needed),
// each with an info.json the crawl reads its fields from and an STL the viewer opens.
import { crc32 } from "node:zlib";

export const ADMIN = "admin";
export const PASSWORD = "e2e-password-123";

/** A cube's corner: one ASCII STL triangle is enough for the viewer. */
const STL = "solid t\nfacet normal 0 0 1\nouter loop\nvertex 0 0 0\nvertex 10 0 0\nvertex 0 10 0\nendloop\nendfacet\nendsolid t\n";

function model(title: string, creator: string, tags: string[]) {
  return [
    { name: "info.json", data: JSON.stringify({ name: title, creator, tags }) },
    { name: `${title.toLowerCase()}.stl`, data: STL.replace(/ t\n/g, ` ${title}\n`) },
  ];
}

export const MODELS = [
  { path: "Ann/Heroes/Knight.zip", title: "Knight", creator: "Ann", members: model("Knight", "Ann", ["knight", "fantasy"]) },
  { path: "Ann/Heroes/Orc.zip", title: "Orc", creator: "Ann", members: model("Orc", "Ann", ["orc", "fantasy"]) },
  { path: "Bob/Dragon.zip", title: "Dragon", creator: "Bob", members: model("Dragon", "Bob", ["dragon"]) },
];

/** A ZIP of stored (uncompressed) members. */
export function zip(members: { name: string; data: string }[]): Buffer {
  const locals: Buffer[] = [];
  const central: Buffer[] = [];
  let offset = 0;
  for (const m of members) {
    const name = Buffer.from(m.name, "utf8");
    const data = Buffer.from(m.data, "utf8");
    const crc = crc32(data);
    const local = Buffer.alloc(30);
    local.writeUInt32LE(0x04034b50, 0);
    local.writeUInt16LE(20, 4); // version needed
    local.writeUInt16LE(0x0800, 6); // UTF-8 names
    local.writeUInt16LE(0, 8); // stored
    local.writeUInt32LE(crc, 14);
    local.writeUInt32LE(data.length, 18);
    local.writeUInt32LE(data.length, 22);
    local.writeUInt16LE(name.length, 26);
    locals.push(local, name, data);
    const entry = Buffer.alloc(46);
    entry.writeUInt32LE(0x02014b50, 0);
    entry.writeUInt16LE(20, 4);
    entry.writeUInt16LE(20, 6);
    entry.writeUInt16LE(0x0800, 8);
    entry.writeUInt32LE(crc, 16);
    entry.writeUInt32LE(data.length, 20);
    entry.writeUInt32LE(data.length, 24);
    entry.writeUInt16LE(name.length, 28);
    entry.writeUInt32LE(offset, 42);
    central.push(entry, name);
    offset += local.length + name.length + data.length;
  }
  const dir = Buffer.concat(central);
  const end = Buffer.alloc(22);
  end.writeUInt32LE(0x06054b50, 0);
  end.writeUInt16LE(members.length, 8);
  end.writeUInt16LE(members.length, 10);
  end.writeUInt32LE(dir.length, 12);
  end.writeUInt32LE(offset, 16);
  return Buffer.concat([...locals, dir, end]);
}
