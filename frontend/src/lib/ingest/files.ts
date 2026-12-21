import { SUPPORTED_EXTENSIONS } from "./state";

export interface ExtractedFiles {
  files: File[];
  skipped: number;
  folderName: string | null;
}

interface FsEntry {
  isFile: boolean;
  isDirectory: boolean;
  name: string;
}

interface FsFileEntry extends FsEntry {
  isFile: true;
  file: (success: (file: File) => void, error?: (err: DOMException) => void) => void;
}

interface FsDirectoryReader {
  readEntries: (success: (entries: FsEntry[]) => void, error?: (err: DOMException) => void) => void;
}

interface FsDirectoryEntry extends FsEntry {
  isDirectory: true;
  createReader: () => FsDirectoryReader;
}

export function isSupportedFilename(name: string): boolean {
  const lower = name.toLowerCase();
  return SUPPORTED_EXTENSIONS.some((ext) => lower.endsWith(ext));
}

// ui[impl ingest.files.filter-supported]
export function filterSupportedFiles(fileList: FileList | File[]): ExtractedFiles {
  const raw = Array.from(fileList);
  const files: File[] = [];
  let skipped = 0;
  const topFolders = new Set<string>();

  for (const file of raw) {
    const rel = (file as File & { webkitRelativePath?: string }).webkitRelativePath;
    if (rel && rel.includes("/")) {
      topFolders.add(rel.split("/")[0]);
    }
    if (isSupportedFilename(file.name)) {
      files.push(file);
    } else {
      skipped += 1;
    }
  }

  const folderName = topFolders.size === 1 ? Array.from(topFolders)[0] : null;
  return { files, skipped, folderName };
}

function readAllDirectoryEntries(reader: FsDirectoryReader): Promise<FsEntry[]> {
  return new Promise((resolve, reject) => {
    const entries: FsEntry[] = [];
    const readBatch = () => {
      reader.readEntries((batch) => {
        if (batch.length === 0) {
          resolve(entries);
          return;
        }
        entries.push(...batch);
        readBatch();
      }, reject);
    };
    readBatch();
  });
}

function readFileEntry(entry: FsFileEntry): Promise<File> {
  return new Promise((resolve, reject) => {
    entry.file(resolve, reject);
  });
}

async function walkEntry(entry: FsEntry, out: File[], counter: { skipped: number }): Promise<void> {
  if (entry.isFile) {
    if (!isSupportedFilename(entry.name)) {
      counter.skipped += 1;
      return;
    }
    const file = await readFileEntry(entry as FsFileEntry);
    out.push(file);
    return;
  }

  if (entry.isDirectory) {
    const reader = (entry as FsDirectoryEntry).createReader();
    const children = await readAllDirectoryEntries(reader);
    for (const child of children) {
      await walkEntry(child, out, counter);
    }
  }
}

export async function extractDroppedFiles(dataTransfer: DataTransfer): Promise<ExtractedFiles> {
  const items = dataTransfer.items;
  if (!items || items.length === 0) {
    return filterSupportedFiles(dataTransfer.files);
  }

  const entries: FsEntry[] = [];
  for (let i = 0; i < items.length; i++) {
    const item = items[i] as DataTransferItem & {
      webkitGetAsEntry?: () => FsEntry | null;
    };
    const entry = item.webkitGetAsEntry?.();
    if (entry) entries.push(entry);
  }

  if (entries.length === 0) {
    return filterSupportedFiles(dataTransfer.files);
  }

  const files: File[] = [];
  const counter = { skipped: 0 };
  const folderName = entries.length === 1 && entries[0].isDirectory ? entries[0].name : null;

  for (const entry of entries) {
    await walkEntry(entry, files, counter);
  }

  return { files, skipped: counter.skipped, folderName };
}
