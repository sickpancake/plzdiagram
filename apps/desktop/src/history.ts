export class DocumentHistory {
  private undoStack: string[] = [];
  private redoStack: string[] = [];

  private readonly limit: number;

  constructor(limit = 100) {
    this.limit = limit;
  }

  record(before: string, current: string) {
    if (before === current) return;
    this.undoStack.push(before);
    if (this.undoStack.length > this.limit) this.undoStack.shift();
    this.redoStack = [];
  }

  undo(current: string): string | undefined {
    const previous = this.undoStack.pop();
    if (previous === undefined) return undefined;
    this.redoStack.push(current);
    return previous;
  }

  redo(current: string): string | undefined {
    const next = this.redoStack.pop();
    if (next === undefined) return undefined;
    this.undoStack.push(current);
    return next;
  }

  get canUndo() {
    return this.undoStack.length > 0;
  }

  get canRedo() {
    return this.redoStack.length > 0;
  }
}
