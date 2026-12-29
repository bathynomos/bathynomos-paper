# The start of a Kindle, as far as Paper sees it: an Upstart, the shell of BusyBox, and
# commands that only write that they were called.
FROM ubuntu:14.04@sha256:64483f3496c1373bfd55348e88694d1c4d0c9b660dee6bfef5e12f43b9933b30
RUN rm -r /etc/init /sbin/initctl && mkdir -p /etc/upstart /mnt/us \
  && dpkg-divert --rename --remove /sbin/initctl
COPY --from=busybox:1.34.1-musl@sha256:8d80daaf06e357574a3891b89e4f81d031768a918c4e72e5fbb99fa9d6813eac /bin/busybox /bin/busybox
RUN ln --symbolic --force busybox /bin/sh
COPY commands /usr/local/bin
COPY jobs /etc/upstart
CMD ["/sbin/init", "--confdir", "/etc/upstart"]
