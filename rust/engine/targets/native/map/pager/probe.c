/* This fragment is inserted only into the disposable SQLite amalgamation. */
static unsigned long long wake_sequence;

static int wake_observed(void){
  return getenv("IH_PG1_CHILD") != NULL;
}

static void wake_pager(const char *stat, int count){
  if( wake_observed() ){
    fprintf(stderr, "PG1 pager %s %d %llu\n", stat, count, wake_sequence++);
  }
}

static int wake_suffix(const char *path, const char *suffix){
  size_t len;
  size_t n;
  if( !path ) return 0;
  len = strlen(path);
  n = strlen(suffix);
  return len >= n && !strcmp(path + len - n, suffix);
}

static void wake_vfs(const char *path, const char *op, int bytes){
  const char *kind = "other";
  if( !wake_observed() ) return;
  if( wake_suffix(path, ".sqlite-wal") ) kind = "wal";
  else if( wake_suffix(path, ".sqlite-journal") ) kind = "journal";
  else if( wake_suffix(path, ".sqlite") ) kind = "main";
  fprintf(stderr, "PG1 vfs %s %s %d %llu\n", kind, op, bytes, wake_sequence++);
}

static void wake_status(sqlite3 *db){
  static const int ops[] = {
    SQLITE_DBSTATUS_CACHE_HIT, SQLITE_DBSTATUS_CACHE_MISS,
    SQLITE_DBSTATUS_CACHE_WRITE, SQLITE_DBSTATUS_CACHE_SPILL
  };
  int i, v[4], high;
  if( !wake_observed() ) return;
  for(i=0; i<4; i++){
    if( sqlite3_db_status(db, ops[i], &v[i], &high, 0)!=SQLITE_OK || high!=0 ){
      fprintf(stderr, "PG1 error could not sample cache counters\n");
      return;
    }
  }
  fprintf(stderr, "PG1 status %d %d %d %d\n", v[0], v[1], v[2], v[3]);
}

static void wake_close_complete(void){
  if( wake_observed() ){
    fprintf(stderr, "PG1 count %llu\n", wake_sequence);
  }
}
