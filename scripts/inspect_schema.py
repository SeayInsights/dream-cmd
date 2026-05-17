import sqlite3
db = sqlite3.connect(r"C:\Users\Dannis Seay\.dream-studio\state\studio.db")
cur = db.cursor()
cur.execute("SELECT name FROM sqlite_master WHERE type='table' ORDER BY name")
tables = [r[0] for r in cur.fetchall()]
for t in tables:
    cur.execute(f"PRAGMA table_info({t})")
    cols = [r[1] for r in cur.fetchall()]
    print(f"{t}: {cols}")
db.close()
