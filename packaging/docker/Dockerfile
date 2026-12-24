# The image ghcr.io/nullptrerror/pave. The workflow `Packages` puts the programs of a release into the
# folders `amd64` and `arm64` next to this file, so nothing is built here.
#
# The base has only the C library, and a user without rights. Its version of glibc is newer than the
# one that the programs need.
FROM gcr.io/distroless/cc-debian13:nonroot
ARG TARGETARCH
COPY ${TARGETARCH}/pave /usr/bin/pave
COPY ${TARGETARCH}/LICENSE ${TARGETARCH}/THIRD-PARTY-LICENSES.txt /usr/share/doc/pave/
WORKDIR /work
ENTRYPOINT ["/usr/bin/pave"]
