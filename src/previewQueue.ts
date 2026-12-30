type Job<File, Size, Result> = {
  file: File
  size: Size
  priority: number
  users: number
  started: boolean
  result: Promise<Result | undefined>
  finish: (value?: Result | Promise<Result>) => void
}

// Share work by snapshot object identity, never by an ID that can be reused
// after a restore. A foreground request can join a prefetch already in flight.
export function previewQueue<File, Size, Result>(load: (file: File, size: Size) => Promise<Result>) {
  const jobs = new Set<Job<File, Size, Result>>()
  let running = 0
  function pump() {
    while (running < 2) {
      let next: Job<File, Size, Result> | undefined
      for (const job of jobs) {
        if (!job.started && (!next || job.priority < next.priority)) next = job
      }
      if (!next) break
      const active = next
      active.started = true
      running++
      active.finish(load(active.file, active.size).finally(() => {
        jobs.delete(active)
        running--
        pump()
      }))
    }
  }
  return (file: File, size: Size, priority: number) => {
    let job = Array.from(jobs).find(item => item.file === file && item.size === size)
    if (!job) {
      let finish!: Job<File, Size, Result>['finish']
      const result = new Promise<Result | undefined>(resolve => { finish = resolve })
      job = { file, size, priority, result, finish, started: false, users: 0 }
      jobs.add(job)
    }
    const shared = job
    shared.priority = Math.min(shared.priority, priority)
    shared.users++
    pump()
    return {
      result: shared.result,
      release() {
        if (--shared.users === 0 && !shared.started) {
          jobs.delete(shared)
          shared.finish()
        }
      },
    }
  }
}
