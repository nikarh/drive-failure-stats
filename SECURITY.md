# Security

drive-failure-stats downloads Backblaze's archives over HTTPS, verifies them and reads the CSVs inside, and its
releases publish the aggregated JSON with signed checksums. Security issues are, for example: a crafted archive or
CSV that makes it write outside its cache or output, or run code; a way around the verification of downloads; or a
release whose files don't match its signed `SHA256SUMS`.

Please report them privately, through
[GitHub's vulnerability reporting](https://github.com/nikarh/drive-failure-stats/security/advisories/new), not in a
public issue.
