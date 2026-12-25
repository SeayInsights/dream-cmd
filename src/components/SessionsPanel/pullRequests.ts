export interface OpenPullRequest {
  number: number;
  title: string;
  url: string;
  head: string;
  base: string;
}

export interface PullRequestFile {
  path: string;
  additions: number;
  deletions: number;
}

export interface PullRequestDetail extends OpenPullRequest {
  body: string;
  additions: number;
  deletions: number;
  files: PullRequestFile[];
}

/** Open pull requests for one folder. The desktop app reads them with `gh` in that folder. */
export interface PullRequestClient {
  list(repo: string): Promise<OpenPullRequest[]>;
  read(repo: string, number: number): Promise<PullRequestDetail>;
}
