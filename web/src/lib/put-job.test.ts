import { QueryClient } from "@tanstack/react-query"
import { describe, expect, test } from "bun:test"

import type { DownloadJob } from "@/lib/api"
import { putJob } from "@/lib/downloads"

const job = (id: string, status: DownloadJob["status"] = "queued") => ({ id, status }) as DownloadJob

describe("putJob", () => {
  test("a new job shows first, before the list is fetched again", () => {
    const client = new QueryClient()
    client.setQueryData(["downloads"], [job("old")])
    putJob(client, job("new"))
    expect(client.getQueryData<DownloadJob[]>(["downloads"])?.map((j) => j.id)).toEqual(["new", "old"])
  })

  test("a job already listed is replaced where it is", () => {
    const client = new QueryClient()
    client.setQueryData(["downloads"], [job("a"), job("b")])
    putJob(client, job("b", "downloading"))
    const jobs = client.getQueryData<DownloadJob[]>(["downloads"])
    expect(jobs?.map((j) => [j.id, j.status])).toEqual([
      ["a", "queued"],
      ["b", "downloading"],
    ])
  })

  test("no list yet stays no list: it's fetched when shown", () => {
    const client = new QueryClient()
    putJob(client, job("new"))
    expect(client.getQueryData(["downloads"])).toBeUndefined()
  })
})
