"""Run one macOS client and report its process high-water mark, including the runtime."""
import os
import sys

pid = os.posix_spawnp(sys.argv[1], sys.argv[1:], os.environ)
_, status, usage = os.wait4(pid, 0)
print(f"{sys.argv[1]} peak RSS {usage.ru_maxrss} bytes")
sys.exit(os.waitstatus_to_exitcode(status))
