/* Loaded in the program of the system that holds the radio, `btmanagerd`, which can hear
 * the buttons of a remote but never starts that part of itself. This starts it, and has
 * Paper search and connect remotes through a socket, a line for each order and each
 * thing that is told. The rest stays with the service of the maker. */

#include <dlfcn.h>
#include <pthread.h>
#include <stddef.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>
#include <sys/socket.h>
#include <sys/un.h>
#include <unistd.h>

#define EXPORT __attribute__((visibility("default")))
#define SOCKET "bathynomos-paper-remotes"
#define MOST 16
#define LOW_ENERGY 2
/* From the numbers that Bluetooth gives. */
#define ADVERTISED_SOME_SERVICES 2
#define ADVERTISED_SERVICES 3
#define ADVERTISED_SHORT_NAME 8
#define ADVERTISED_NAME 9
#define KEYS_AND_BUTTONS 0x1812
/* What a remote advertises, and what it answers. */
#define ADVERTISED 62

typedef uint8_t address_t[6];

/* As Bluedroid has them, up to what is used here. */
#define APART 2
#define BEING_APART 3
#define BUSY 4
struct callbacks {
  size_t size;
  void (*link)(address_t address, int state);
  void *others[16];
};
struct remotes {
  size_t size;
  int (*init)(struct callbacks *);
  int (*connect)(address_t);
  int (*disconnect)(address_t);
};
#define HEARD 0
struct heard {
  address_t address;
  uint8_t class[3], needs_no_name, is_limited;
  int8_t strength;
  const uint8_t *advertised;
  uint8_t result, address_kind;
};

/* Those of Bluedroid, looked for by their names. */
static struct {
  const struct remotes *(*remotes)(void);
  void (*search)(uint8_t is_on, uint8_t seconds, void (*tell)(uint8_t, const struct heard *));
  void (*keep)(address_t, uint8_t *name, uint8_t kind);
  int (*keep_address_kind)(address_t, uint8_t kind);
} bluedroid;
static const struct remotes *remotes;

static pthread_mutex_t lock = PTHREAD_MUTEX_INITIALIZER;
/* All under the lock. */
static int paper = -1;
/* Those that were told since the search began: each is heard many times. */
static address_t found[MOST];
static int count;

/* Never waits for Paper. */
static void tell(const char *what, const uint8_t *it, const char *name) {
  char line[320];
  int length = snprintf(line, sizeof line, "%s %02X:%02X:%02X:%02X:%02X:%02X %s\n", what, it[0],
                        it[1], it[2], it[3], it[4], it[5], name);
  if (paper >= 0) send(paper, line, length, MSG_DONTWAIT | MSG_NOSIGNAL);
}

/* That one is connected is told by its buttons, which come only then. */
static void on_link(address_t address, int state) {
  /* The states after these are ways to fail. */
  if (state < APART || state == BEING_APART) return;
  pthread_mutex_lock(&lock);
  tell("apart", address, "");
  pthread_mutex_unlock(&lock);
}

static int is_new(const address_t address) {
  int at = 0;
  pthread_mutex_lock(&lock);
  while (at < count && memcmp(found[at], address, sizeof(address_t))) at++;
  int is_new = at == count && count < MOST;
  if (is_new) memcpy(found[count++], address, sizeof(address_t));
  pthread_mutex_unlock(&lock);
  return is_new;
}

/* What it advertises is made of parts: a length, a kind, then what is told. */
static void on_heard(uint8_t event, const struct heard *heard) {
  if (event != HEARD || !heard->advertised) return;
  uint8_t name[249] = {0};
  int has_keys = 0;
  const uint8_t *at = heard->advertised, *end = at + ADVERTISED;
  while (at < end && *at && at + *at < end) {
    int length = *at - 1, kind = at[1];
    const uint8_t *told = at + 2;
    if (kind == ADVERTISED_SOME_SERVICES || kind == ADVERTISED_SERVICES) {
      for (int i = 0; i + 1 < length; i += 2) {
        has_keys |= (told[i] | told[i + 1] << 8) == KEYS_AND_BUTTONS;
      }
    } else if (kind == ADVERTISED_NAME || kind == ADVERTISED_SHORT_NAME) {
      memset(name, 0, sizeof name);
      for (int i = 0; i < length; i++) name[i] = told[i] < ' ' ? ' ' : told[i];
    }
    at += *at + 1;
  }
  if (!has_keys || !*name || !is_new(heard->address)) return;
  address_t address;
  memcpy(address, heard->address, sizeof address);
  /* The service then pairs it as it does the others. */
  bluedroid.keep(address, name, LOW_ENERGY);
  bluedroid.keep_address_kind(address, heard->address_kind);
  pthread_mutex_lock(&lock);
  tell("found", address, (const char *)name);
  pthread_mutex_unlock(&lock);
}

static void obey(const char *line) {
  unsigned seconds, it[6];
  address_t address;
  if (sscanf(line, "search %u", &seconds) == 1) {
    pthread_mutex_lock(&lock);
    count = 0;
    pthread_mutex_unlock(&lock);
    bluedroid.search(1, seconds, on_heard);
  } else if (!strcmp(line, "stop\n")) {
    bluedroid.search(0, 0, NULL);
  }
  const char *told = strchr(line, ' ');
  if (!told || sscanf(told, "%x:%x:%x:%x:%x:%x", it, it + 1, it + 2, it + 3, it + 4, it + 5) != 6) {
    return;
  }
  for (int i = 0; i < 6; i++) address[i] = it[i];
  if (!strncmp(line, "connect ", 8)) {
    int result = remotes->connect(address);
    if (result && result != BUSY) on_link(address, APART);
  } else if (!strncmp(line, "disconnect ", 11)) {
    remotes->disconnect(address);
  }
}

/* Any program can find the socket. */
static int is_root(int client) {
  struct ucred who;
  socklen_t size = sizeof who;
  return !getsockopt(client, SOL_SOCKET, SO_PEERCRED, &who, &size) && !who.uid;
}

static void *serve(void *unused) {
  (void)unused;
  struct sockaddr_un name = {.sun_family = AF_UNIX};
  memcpy(name.sun_path + 1, SOCKET, sizeof SOCKET - 1);
  int server = socket(AF_UNIX, SOCK_STREAM | SOCK_CLOEXEC, 0);
  if (bind(server, (struct sockaddr *)&name,
           offsetof(struct sockaddr_un, sun_path) + sizeof SOCKET) ||
      listen(server, 1)) {
    return NULL;
  }
  for (;;) {
    int client = accept4(server, NULL, NULL, SOCK_CLOEXEC);
    FILE *orders = client < 0 || !is_root(client) ? NULL : fdopen(client, "r");
    if (!orders) {
      if (client >= 0) close(client);
      sleep(1);
      continue;
    }
    pthread_mutex_lock(&lock);
    paper = client;
    pthread_mutex_unlock(&lock);
    char line[64];
    while (fgets(line, sizeof line, orders)) obey(line);
    pthread_mutex_lock(&lock);
    paper = -1;
    pthread_mutex_unlock(&lock);
    fclose(orders);
  }
}

/* Nothing is started where a part of it is missing. */
static int find(void) {
  void *library = dlopen("libbluetooth.so", RTLD_LAZY | RTLD_NOLOAD);
  if (!library) return 0;
  bluedroid.remotes = dlsym(library, "btif_hh_get_interface");
  bluedroid.search = dlsym(library, "BTA_DmBleObserve");
  bluedroid.keep = dlsym(library, "btif_dm_update_ble_remote_properties");
  bluedroid.keep_address_kind = dlsym(library, "btif_storage_set_remote_addr_type");
  return bluedroid.remotes && bluedroid.search && bluedroid.keep && bluedroid.keep_address_kind;
}

/* What the system calls last before its radio can be turned on. */
EXPORT int bthal_gatt_hal_init(void *device) {
  static struct callbacks callbacks = {.size = sizeof callbacks, .link = on_link};
  int (*next)(void *) = dlsym(RTLD_NEXT, "bthal_gatt_hal_init");
  int result = next(device);
  pthread_t thread;
  if (find() && (remotes = bluedroid.remotes()) && !remotes->init(&callbacks) &&
      !pthread_create(&thread, NULL, serve, NULL)) {
    pthread_detach(thread);
  }
  return result;
}
