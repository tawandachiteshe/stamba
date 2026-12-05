"""Radicale rights from a file, re-read when the file changes.

Radicale's own `from_file` backend reads the rights file once, at start-up, so a calendar shared
from the dashboard would only apply after a restart. This backend checks the file before each
decision and loads it again when it has been replaced or edited. A file that doesn't parse is
logged and ignored: the last good rules stay in force.

Use with `[rights] type = stamba_rights`, with this file's folder on PYTHONPATH.
"""

import configparser
import os
import threading

from radicale.log import logger
from radicale.rights import from_file


class Rights(from_file.Rights):
    def __init__(self, configuration):
        super().__init__(configuration)
        self._lock = threading.Lock()
        self._loaded = self._stamp()

    def _stamp(self):
        try:
            st = os.stat(self._filename)
        except OSError:
            return None
        return (st.st_ino, st.st_mtime_ns, st.st_size)

    def _reload_if_changed(self):
        stamp = self._stamp()
        if stamp is None or stamp == self._loaded:
            return
        with self._lock:
            if stamp == self._loaded:
                return
            rules = configparser.ConfigParser()
            try:
                with open(self._filename, "r") as f:
                    rules.read_file(f)
            except Exception as e:
                logger.error("Keeping the previous rights: can't read %r: %s",
                             self._filename, e)
            else:
                self._rights_config = rules
                logger.info("Reloaded rights file %r", self._filename)
            self._loaded = stamp

    def authorization(self, user, path):
        self._reload_if_changed()
        return super().authorization(user, path)
